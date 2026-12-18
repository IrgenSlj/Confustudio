//! The app driven headless the way a person drives it: controls are found
//! by their accessible labels, pressed and dragged with a pointer or with
//! fingers, and what reaches a real engine is read back.

use confu_app::wire::note;
use confu_app::{App, Message, speaker};
use confu_engine::status::Status;
use confu_engine::{Engine, Patch, protocol};
use confu_sdk::Expr;
use confu_session::{Actor, Input, Session, State};
use confu_song::{Command, PatternId, Project, Slot, Step, TrackKind, descriptor};
use confu_surface::{Phase, Point, Touch};
use confu_widgets::strings::Text;
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
use confu_widgets::vector::{Icon, Icons};
use egui::accesskit::{
    Action, ActionData, ActionRequest, AriaCurrent, Invalid, Live, Node, NodeId, Role, Toggled,
    TreeId,
};
use egui::{
    Color32, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, TouchPhase, Vec2, pos2, vec2,
};

/// The mouse's contact, as the page names it.
const MOUSE: u64 = 1;

/// The app, a real engine fed its messages, the newest accessibility
/// tree, and what the page was told.
struct Driver {
    app: App,
    engine: Engine,
    time: f64,
    nodes: Vec<(NodeId, Node)>,
    focus: Option<NodeId>,
    /// When the last frame asked for another, in milliseconds.
    again: Option<f64>,
    /// The looks the page was told to keep, in order, and the settings.
    themes: Vec<&'static str>,
    /// Times the page was asked to switch full screen.
    fulls: u32,
    kept: Vec<String>,
    /// The window, in the page's pixels.
    window: Vec2,
    /// The notes sent the engine: slot, on, pitch, velocity.
    notes: Vec<(u16, bool, f32, f32)>,
    /// The held notes' shapes sent: slot, dimension, pitch, value.
    shapes: Vec<(u16, Expr, f32, f32)>,
    /// The selected tracks the engine was told, in order.
    selected: Vec<Option<u32>>,
    /// The last frame's meshes, in paint order.
    painted: Vec<egui::ClippedPrimitive>,
}

impl Driver {
    fn new() -> Self {
        Self::sized(vec2(1024.0, 768.0))
    }

    /// A driver with the mixer in the middle, a strip a track.
    fn in_mixer() -> Self {
        let mut d = Self::new();
        d.key("KeyW", Modifiers::NONE);
        d
    }

    /// A driver whose window is `window` pixels.
    fn sized(window: Vec2) -> Self {
        Self::with(Project::legacy_factory(), window)
    }

    /// A driver on `project`.
    fn with(project: Project, window: Vec2) -> Self {
        let mut d = Self {
            app: App::new(project),
            engine: Engine::new(&confu_modules::MODULES, 48_000.0, 128),
            time: 0.0,
            nodes: Vec::new(),
            focus: None,
            again: None,
            themes: Vec::new(),
            fulls: 0,
            kept: Vec::new(),
            window,
            notes: Vec::new(),
            shapes: Vec::new(),
            selected: Vec::new(),
            painted: Vec::new(),
        };
        // The first frame lays out; presses hit what it laid out.
        d.frame(Vec::new());
        d
    }

    /// One display frame with `events`; feeds the engine what it queued.
    fn frame(&mut self, events: Vec<Event>) {
        self.step(events, Vec::new());
    }

    /// One display frame, with `touches` ahead of it as the page sends
    /// them.
    fn step(&mut self, events: Vec<Event>, touches: Vec<Touch>) {
        self.time += 1.0 / 60.0;
        for touch in touches {
            self.app.touch(touch, self.time * 1000.0);
        }
        let mut frame = self.app.frame(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.window)),
            time: Some(self.time),
            events,
            ..RawInput::default()
        });
        // Painted by no one: egui asks that dropping them be on purpose.
        frame.textures.clear();
        if let Some(update) = frame.platform.accesskit_update {
            self.nodes = update.nodes;
            self.focus = Some(update.focus);
        }
        self.again = frame.again;
        self.painted = frame.primitives;
        self.themes.extend(frame.theme);
        self.fulls += u32::from(frame.full);
        self.kept.extend(frame.settings);
        for message in self.app.messages() {
            match message {
                Message::Load(text) => self
                    .engine
                    .load(&Patch::from_json(&text, &confu_modules::MODULES).expect("a patch")),
                Message::Records(bytes) => {
                    for op in protocol::decode(&bytes).flatten() {
                        match op {
                            protocol::Op::Note {
                                slot,
                                on,
                                pitch,
                                velocity,
                            } => self.notes.push((slot, on, pitch, velocity)),
                            protocol::Op::Select { track } => self.selected.push(track),
                            protocol::Op::NoteExpr {
                                slot,
                                expr,
                                pitch,
                                value,
                            } => self.shapes.push((slot, expr, pitch, value)),
                            _ => {}
                        }
                    }
                    assert!(protocol::apply(&mut self.engine, &bytes).is_ok());
                }
            }
        }
    }

    /// The glyph on the control named `label`: the last colour painted
    /// opaque inside its edge, the box of the points in that colour, and
    /// every opaque colour there.
    fn ink(&self, label: &str) -> (Rect, Vec<Color32>) {
        let b = self.node(label).bounds().expect("bounds");
        let inside = Rect::from_min_max(
            pos2(b.x0 as f32, b.y0 as f32),
            pos2(b.x1 as f32, b.y1 as f32),
        )
        .shrink(3.0);
        let opaque: Vec<_> = (self.painted.iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
                _ => None,
            })
            .flatten()
            .filter(|v| v.color.a() == 255 && inside.contains(v.pos))
            .collect();
        let Some(last) = opaque.last().map(|v| v.color) else {
            return (Rect::NOTHING, Vec::new());
        };
        let drawn = (opaque.iter().filter(|v| v.color == last)).fold(Rect::NOTHING, |r, v| {
            r.union(Rect::from_min_max(v.pos, v.pos))
        });
        (drawn, opaque.iter().map(|v| v.color).collect())
    }

    /// The control named `label`, by its own label or a visible label
    /// beside it.
    fn node(&self, label: &str) -> &Node {
        self.nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| self.name(n).as_deref() == Some(label))
            .unwrap_or_else(|| panic!("no control labelled {label:?}"))
    }

    fn name(&self, node: &Node) -> Option<String> {
        node.label().map(str::to_owned).or_else(|| {
            let by = node.labelled_by().first()?;
            let (_, label) = self.nodes.iter().find(|(id, _)| id == by)?;
            label.value().map(str::to_owned)
        })
    }

    /// Where the control named `label` shows, in the page's pixels.
    fn centre(&self, label: &str) -> Pos2 {
        let b = self.node(label).bounds().expect("a control has bounds");
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32) * self.scale()
    }

    /// Pixels a point: the tree's root carries it, for a screen reader to
    /// find the controls on the screen.
    fn scale(&self) -> f32 {
        let root = self.nodes.iter().find_map(|(_, n)| n.transform());
        root.map_or(1.0, |t| t.as_coeffs()[0] as f32)
    }

    /// The mouse pressed at `at`: egui's pointer, and a finger for the
    /// kernel while the button is down.
    fn down(&mut self, at: Pos2) {
        let touch = touch(MOUSE, Phase::Down, at);
        self.step(vec![Event::PointerMoved(at), button(at, true)], vec![touch]);
    }

    fn moved(&mut self, at: Pos2) {
        let touch = touch(MOUSE, Phase::Move, at);
        self.step(vec![Event::PointerMoved(at)], vec![touch]);
    }

    fn up(&mut self, at: Pos2) {
        self.step(vec![button(at, false)], vec![touch(MOUSE, Phase::Up, at)]);
    }

    /// Fingers that only the kernel sees, in one frame.
    fn fingers(&mut self, touches: &[(u64, Phase, Pos2)]) {
        let touches = touches.iter().map(|&(c, p, at)| touch(c, p, at)).collect();
        self.step(Vec::new(), touches);
    }

    /// An assistive action on the control named `label`.
    fn assist(&mut self, label: &str, action: Action, data: Option<ActionData>) {
        let target_node = (self.nodes.iter())
            .find(|(_, n)| self.name(n).as_deref() == Some(label))
            .map(|(id, _)| *id)
            .expect("a control");
        self.frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data,
        })]);
    }

    /// The index of the track named `name`.
    fn track(&self, name: &str) -> usize {
        let tracks = self.app.session().project().tracks();
        tracks.iter().position(|t| t.name == name).expect("a track")
    }

    /// The label of track `n`'s fader.
    fn level(&self, n: usize) -> String {
        Text::Level.with(&self.app.session().project().tracks()[n].name)
    }

    /// A key pressed and let go where `code` sits, with `modifiers`.
    fn key(&mut self, code: &str, modifiers: Modifiers) {
        let key = Key::from_name(code).expect("a key code");
        let event = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        };
        // As the page reports them: the modifiers held change first.
        self.frame(vec![Event::ModifiersChanged(modifiers), event(true)]);
        self.frame(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
    }

    /// Types `text` as a keyboard does: each key down, its character,
    /// then the key up.
    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let key = Key::from_name(&c.to_ascii_uppercase().to_string());
            let event = |pressed| Event::Key {
                key: key.unwrap_or(Key::Space),
                physical_key: key,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![event(true), Event::Text(c.to_string())]);
            self.frame(vec![event(false)]);
        }
    }

    /// Tabs to the control named `label`.
    fn focus_on(&mut self, label: &str) {
        for _ in 0..80 {
            let focused = (self.nodes.iter()).find(|(id, _)| Some(*id) == self.focus);
            if focused.is_some_and(|(_, n)| self.name(n).as_deref() == Some(label)) {
                return;
            }
            self.key("Tab", Modifiers::NONE);
        }
        panic!("Tab never reaches {label:?}");
    }

    /// Whether anything is named or reads `text`.
    /// The bank the screen's slider wheel shows.
    fn bank(&self) -> String {
        let group = (self.nodes.iter().map(|(_, n)| n))
            .filter_map(|n| self.name(n))
            .find(|n| n.starts_with("Screen sliders: "));
        group.expect("the slider wheel")["Screen sliders: ".len()..].to_owned()
    }

    fn shows(&self, text: &str) -> bool {
        (self.nodes.iter())
            .any(|(_, n)| n.value() == Some(text) || self.name(n).as_deref() == Some(text))
    }

    /// What reads `text`, not its runs of text.
    fn node_reading(&self, text: &str) -> &Node {
        (self.nodes.iter().map(|(_, n)| n))
            .find(|n| n.value() == Some(text) && n.role() != Role::TextRun)
            .unwrap_or_else(|| panic!("nothing reads {text:?}"))
    }

    /// What the status reads out: empty while no message goes by.
    fn status(&self) -> Option<String> {
        (self.nodes.iter().map(|(_, n)| n))
            .find(|n| n.role() == Role::Status)
            .map(|n| n.value().unwrap_or_default().to_owned())
    }

    /// What the status reads out a frame on, once it has caught up with
    /// what the last frame did.
    fn said(&mut self) -> Option<String> {
        self.frame(Vec::new());
        self.status()
    }

    /// Taps CONFU once for each of `deck`, and asserts it dealt each once.
    /// Returns what it said, in order.
    fn greetings(&mut self, deck: &[Text]) -> Vec<String> {
        let mut said = Vec::new();
        for _ in deck {
            self.tap(Text::Confu.name());
            said.push(self.status().expect("a status"));
        }
        let mut sorted = said.clone();
        sorted.sort();
        let mut all: Vec<String> = deck.iter().map(|t| t.name().to_owned()).collect();
        all.sort();
        assert_eq!(sorted, all, "each once: {said:?}");
        said
    }

    /// `ms` milliseconds go by between two display frames.
    fn later(&mut self, ms: f64) {
        self.time += ms / 1000.0;
        self.frame(Vec::new());
    }

    /// The wheel turned `by` pixels over `at`, as a page reports it.
    fn wheel(&mut self, at: Pos2, by: Vec2) {
        self.wheel_in(at, by, MouseWheelUnit::Point);
    }

    /// The wheel turned `by` in `unit`s over `at`.
    fn wheel_in(&mut self, at: Pos2, by: Vec2, unit: MouseWheelUnit) {
        let turn = Event::MouseWheel {
            unit,
            delta: by,
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at), turn]);
    }

    /// Display frames for `ms` milliseconds.
    fn idle(&mut self, ms: f64) {
        for _ in 0..(ms * 60.0 / 1000.0).ceil() as usize {
            self.frame(Vec::new());
        }
    }

    fn playing(&self) -> bool {
        !matches!(self.app.session().transport().state(), State::Stopped)
    }

    fn can_undo(&self) -> bool {
        self.app.session().history().can_undo()
    }

    fn tap(&mut self, label: &str) {
        let at = self.centre(label);
        self.tap_at(at);
    }

    fn tap_at(&mut self, at: Pos2) {
        self.down(at);
        self.up(at);
    }

    /// Drags from a control's centre by `dx` pixels, in steps.
    fn drag(&mut self, label: &str, dx: f32) {
        self.drag_by(label, vec2(dx, 0.0));
    }

    /// Drags from a control's centre by `by` pixels, in steps.
    fn drag_by(&mut self, label: &str, by: Vec2) {
        let from = self.centre(label);
        self.down(from);
        for k in 1..=8 {
            self.moved(from + by * k as f32 / 8.0);
        }
        self.up(from + by);
    }

    /// Steps the focused track plays in the pattern the pads show.
    fn length(&self) -> u32 {
        let (session, selection) = (self.app.session(), self.app.session().selection());
        let track = selection.track().expect("a focused track");
        let sequence = session.project().sequence(track, selection.pattern());
        sequence.expect("a sequence").length
    }

    /// Every track's length in the pattern the pads show.
    fn lengths(&self) -> Vec<u32> {
        let (session, selection) = (self.app.session(), self.app.session().selection());
        let project = session.project();
        (project.tracks().iter())
            .filter_map(|t| project.sequence(t.seq, selection.pattern()))
            .map(|s| s.length)
            .collect()
    }

    /// The bar the pads show, from 0.
    fn bar(&self) -> usize {
        self.app.session().selection().bar()
    }

    /// Plays `frames` of the engine, then gives the app the engine's
    /// status as a host does, and draws a frame. Returns the loudest
    /// sample it played.
    fn hear(&mut self, frames: usize) -> f32 {
        let (mut left, mut right) = (vec![0.0; 128], vec![0.0; 128]);
        let mut peak = 0.0_f32;
        for n in (0..frames).step_by(128) {
            let n = (frames - n).min(128);
            self.engine.process(&mut left[..n], &mut right[..n]);
            peak = (left[..n].iter().chain(&right[..n])).fold(peak, |p, x| p.max(x.abs()));
        }
        let mut status = Status {
            flags: if self.engine.playing() {
                confu_engine::status::PLAYING
            } else {
                0
            },
            ticks: self.engine.position(),
            ..Status::default()
        };
        self.engine.playheads(&mut status.playheads);
        self.app.status(status, self.time * 1000.0);
        self.frame(Vec::new());
        peak
    }

    /// Whether the engine holds track `n`'s sequencer, from 0, muted.
    fn silent(&self, n: usize) -> bool {
        let project = self.app.session().project();
        let seq = project.tracks()[n].seq;
        let slot = confu_song::slot_of(project, seq).expect("a slot") as usize;
        let mute = (confu_song::descriptor("confu.seq").and_then(|d| d.param_index("mute")))
            .expect("the sequencer has a mute");
        self.engine.params(slot).expect("the slot")[mute] == 1.0
    }

    /// Frames of the engine a sixteenth lasts.
    fn sixteenth(&self) -> usize {
        (48_000.0 * 60.0 / self.engine.tempo() / 4.0).round() as usize
    }

    /// The step of the pad marked as the playing one, counted from 1.
    fn playing_pad(&self) -> Option<String> {
        self.nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.aria_current() == Some(AriaCurrent::Step))
            .and_then(|n| self.name(n))
    }

    /// Whether the control named `label` takes presses, once the frame
    /// after the last has drawn what it did.
    fn enabled(&mut self, label: &str) -> bool {
        self.frame(Vec::new());
        !self.node(label).is_disabled()
    }

    /// The mixer's engine value of `param`.
    /// The focused track's step `n` in the pattern the pads show, if on.
    fn step_at(&self, n: usize) -> Option<Step> {
        let (session, selection) = (self.app.session(), self.app.session().selection());
        let sequence = session
            .project()
            .sequence(selection.track()?, selection.pattern())?;
        sequence.steps[n].clone()
    }

    fn lit(&self, n: usize) -> bool {
        self.step_at(n).is_some()
    }

    /// Where pad `n`, counted from 0, shows.
    fn pad(&self, n: usize) -> Pos2 {
        self.centre(&Text::Pad.with(n + 1))
    }

    /// A dark pad with two more pads after it in its row.
    fn dark_row(&self) -> usize {
        (0..16)
            .find(|&n| n % 4 < 2 && !self.lit(n))
            .expect("a dark pad")
    }

    /// One finger sliding over `pads` in turn, a frame a pad, lifted on
    /// the last.
    fn slide(&mut self, contact: u64, pads: &[usize]) {
        let at: Vec<Pos2> = pads.iter().map(|&n| self.pad(n)).collect();
        self.fingers(&[(contact, Phase::Down, at[0])]);
        for &to in &at[1..] {
            self.fingers(&[(contact, Phase::Move, to)]);
        }
        self.fingers(&[(contact, Phase::Up, at[at.len() - 1])]);
    }

    /// Focuses the track named `name` from its digit key.
    fn focus_track(&mut self, name: &str) {
        let digit = format!("Digit{}", self.track(name) + 1);
        self.key(&digit, Modifiers::NONE);
    }

    /// The notes sent the engine since the last call.
    fn sent(&mut self) -> Vec<(u16, bool, f32, f32)> {
        std::mem::take(&mut self.notes)
    }

    /// The keys' labels.
    fn keys(&self) -> Vec<String> {
        (self.nodes.iter().filter_map(|(_, n)| self.name(n)))
            .filter(|n| n.starts_with("Play "))
            .collect()
    }

    /// Where the pads show, taken while they are steps.
    fn pads(&self) -> Vec<Pos2> {
        (0..16).map(|n| self.pad(n)).collect()
    }

    /// The label of the key at `at`, in the page's pixels.
    fn key_at(&self, at: Pos2) -> String {
        let at = at / self.scale();
        (self.keys().into_iter())
            .find(|k| {
                let b = self.node(k).bounds().expect("bounds");
                (b.x0..b.x1).contains(&f64::from(at.x)) && (b.y0..b.y1).contains(&f64::from(at.y))
            })
            .unwrap_or_else(|| panic!("no key at {at:?}"))
    }

    /// Whether the switch named `label` is on, once the frame after the
    /// last has drawn it.
    fn on(&mut self, label: &str) -> bool {
        self.frame(Vec::new());
        self.node(label).toggled() == Some(Toggled::True)
    }

    /// The focused track's plain step.
    fn plain(&self) -> Step {
        let (session, selection) = (self.app.session(), self.app.session().selection());
        let tracks = session.project().tracks();
        let track = tracks.iter().find(|t| Some(t.seq) == selection.track());
        track.expect("a focused track").default_step()
    }

    fn picks(&self) -> Vec<usize> {
        self.app.session().selection().picks().iter().collect()
    }

    /// The name of the control with the focus.
    fn focused(&self) -> Option<String> {
        let (_, node) = self.nodes.iter().find(|(id, _)| Some(*id) == self.focus)?;
        self.name(node)
    }

    fn mixer(&self, param: &str) -> f32 {
        let index = descriptor("confu.mixer")
            .and_then(|d| d.params.iter().position(|p| p.id == param))
            .expect("a mixer param");
        self.engine.params(Slot::MIXER as usize).expect("the mixer")[index]
    }
}

fn touch(contact: u64, phase: Phase, at: Pos2) -> Touch {
    Touch {
        contact,
        phase,
        at: Point::new(at.x, at.y),
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn play_starts_the_engine_when_the_finger_lands() {
    let mut d = Driver::new();
    assert!(!d.engine.playing());
    let at = d.centre("Play");
    d.down(at);
    assert!(
        d.engine.playing(),
        "playing on the press, before any release"
    );
    d.up(at);
    assert!(d.engine.playing(), "the release does nothing more");
    assert!(d.node("Pause").role() == Role::Button);
    d.tap("Pause");
    assert!(!d.engine.playing());
}

/// A tap whose press and release reach the same frame, as a trackpad's
/// tap sends them, still acts, once.
#[test]
fn a_tap_quicker_than_a_frame_still_acts_once() {
    let mut d = Driver::new();
    let at = d.centre("Play");
    let tap = |d: &mut Driver, at| {
        d.step(
            vec![Event::PointerMoved(at), button(at, true), button(at, false)],
            vec![touch(MOUSE, Phase::Down, at), touch(MOUSE, Phase::Up, at)],
        );
    };
    tap(&mut d, at);
    assert!(d.engine.playing());
    d.frame(Vec::new());
    assert!(d.engine.playing(), "acts once");
    let pause = d.centre("Pause");
    tap(&mut d, pause);
    assert!(!d.engine.playing());
}

#[test]
fn a_fader_drag_reaches_the_engine_and_undoes_in_one_step() {
    let mut d = Driver::in_mixer();
    let label = format!("{} level", d.app.session().project().tracks()[0].name);
    let before = d.mixer("ch1_gain");
    d.drag(&label, -120.0);
    let after = d.mixer("ch1_gain");
    assert!(
        after < before - 1.0,
        "the drag pulled the fader down: {before} → {after}"
    );
    d.tap("Undo");
    assert_eq!(
        d.mixer("ch1_gain").to_bits(),
        before.to_bits(),
        "one step undoes the whole drag"
    );
    d.tap("Redo");
    assert_eq!(d.mixer("ch1_gain").to_bits(), after.to_bits());
}

/// A finger resting on a fader longer than a lease still holds its drag:
/// the frames go on while it is down, so the whole drag is one step.
#[test]
fn a_drag_that_rests_midway_is_still_one_step() {
    let mut d = Driver::in_mixer();
    let label = format!("{} level", d.app.session().project().tracks()[0].name);
    let before = d.mixer("ch1_gain");
    let from = d.centre(&label);
    d.down(from);
    d.moved(from + vec2(-40.0, 0.0));
    for _ in 0..180 {
        d.frame(Vec::new());
    }
    d.moved(from + vec2(-80.0, 0.0));
    d.up(from + vec2(-80.0, 0.0));
    assert!(d.mixer("ch1_gain") < before - 1.0);
    d.tap("Undo");
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
}

#[test]
fn mute_and_tempo_reach_the_engine() {
    let mut d = Driver::in_mixer();
    let name = d.app.session().project().tracks()[0].name.clone();
    assert_eq!(d.mixer("ch1_mute"), 0.0);
    d.tap(&format!("{name} mute"));
    assert_eq!(d.mixer("ch1_mute"), 1.0);
    let tempo = d.engine.tempo();
    d.drag("Tempo", 40.0);
    assert!(d.engine.tempo() > tempo, "{tempo} → {}", d.engine.tempo());
}

/// Record arms, red on the glass; Play then counts one bar in before it
/// records from the downbeat, and disarmed, Play plays at once. The
/// CLICK light, like Shift+K, switches the click the engine plays.
#[test]
fn armed_record_counts_one_bar_before() {
    let mut d = Driver::new();
    let reads = |d: &Driver, label: &str| {
        let node = d.node(label);
        node.value().unwrap_or_default().to_owned()
    };
    // Runs the engine `frames` on, and reports its clock to the app as
    // the page does.
    let run = |d: &mut Driver, frames: usize| {
        d.hear(frames);
        let (frame, playing) = (d.engine.frame(), d.engine.playing());
        d.app.clock(frame, 48_000.0, playing);
        d.frame(Vec::new());
    };
    let click = Text::Click.name();
    assert!(!d.on(click), "the click starts off");
    d.tap(click);
    assert!(d.on(click));
    assert!(d.engine.click(), "the engine clicks");

    d.tap(Text::Record.name());
    assert_eq!(reads(&d, Text::Transport.name()), Text::Armed.name());
    d.tap(Text::Play.name());
    run(&mut d, 4_800);
    assert_eq!(reads(&d, Text::Transport.name()), Text::Count.name());
    assert_eq!(reads(&d, Text::Position.name()), "1.1", "the count holds");
    assert!(d.engine.counting_in());
    // A bar of 4 beats at the song's tempo, and a beat into the song.
    let beat = (48_000.0 * 60.0 / d.engine.tempo()).round() as usize;
    run(&mut d, 5 * beat);
    assert_eq!(reads(&d, Text::Transport.name()), Text::Rec.name());
    assert_ne!(reads(&d, Text::Position.name()), "1.1", "it moves on");

    d.tap(Text::Stop.name());
    run(&mut d, 128);
    d.tap(Text::Record.name());
    assert_eq!(reads(&d, Text::Transport.name()), Text::Stop.name());
    d.tap(Text::Play.name());
    run(&mut d, 4_800);
    assert_eq!(reads(&d, Text::Transport.name()), Text::Play.name());
    assert!(!d.engine.counting_in(), "no count without the arm");

    d.key("KeyK", Modifiers::SHIFT);
    assert!(!d.on(click), "Shift+K switches it back");
    assert!(!d.engine.click());
}

/// A driver on the factory song with an empty second pattern "Empty";
/// with the first pattern's ID and the empty one's.
fn two_patterns() -> (Driver, PatternId, PatternId) {
    let mut session = Session::new(Project::legacy_factory());
    let first = session.cue().pattern;
    let empty = session.project().fresh_pattern_id().expect("room for one");
    let name = "Empty".into();
    let add = Command::AddPattern {
        pattern: empty,
        name,
        copy: None,
        at: 1,
    };
    session.apply(Actor::User, None, add, 0.0).unwrap();
    let d = Driver::with(session.project().clone(), vec2(1024.0, 768.0));
    (d, first, empty)
}

/// C1, C12: ] chooses the next pattern, and the engine starts it when the
/// playing one ends its loop; [ goes back the same way.
#[test]
fn selecting_a_pattern_cues_it_for_the_loop_end() {
    let (mut d, first, empty) = two_patterns();
    let cued = |d: &Driver| {
        let s = d.app.session();
        (s.cue().pattern, s.selection().pattern())
    };
    let lp = *d.lengths().iter().max().unwrap() as usize * d.sixteenth();
    d.tap(Text::Play.name());
    assert!(d.hear(lp / 4) > 0.1, "the first pattern plays");
    d.key("BracketRight", Modifiers::NONE);
    assert_eq!(cued(&d), (empty, empty));
    assert!(d.hear(lp / 2) > 0.1, "until its loop ends");
    d.hear(lp / 4 + 2 * lp);
    assert!(
        d.hear(lp) < 0.005,
        "then the empty one, once the tails ring out"
    );
    d.key("BracketLeft", Modifiers::NONE);
    assert_eq!(cued(&d), (first, first));
    assert!(d.hear(2 * lp) > 0.1, "and the first again");
}

/// While playing, the glass reads the pattern the selected track plays,
/// and the one cued until the track really switches; meanwhile the pads,
/// which show the cued one, mark no step.
#[test]
fn the_glass_shows_the_playing_pattern_until_the_track_switches() {
    let (mut d, first, _) = two_patterns();
    let reads = |d: &Driver| {
        let node = d.node(Text::Playback.name());
        node.value().unwrap_or_default().to_owned()
    };
    let name = d
        .app
        .session()
        .project()
        .pattern(first)
        .unwrap()
        .name
        .clone();
    let lp = *d.lengths().iter().max().unwrap() as usize * d.sixteenth();
    assert!(!d.shows(Text::Playback.name()), "nothing plays");
    d.tap(Text::Play.name());
    d.hear(lp / 4);
    assert_eq!(reads(&d), Text::PlayingIs.with(&name));
    assert!(d.playing_pad().is_some());
    d.key("BracketRight", Modifiers::NONE);
    d.hear(lp / 4);
    let both = [Text::PlayingIs.with(&name), Text::QueuedIs.with("Empty")];
    assert_eq!(reads(&d), both.join(", "));
    assert_eq!(d.playing_pad(), None, "the pads show the pattern to come");
    d.hear(lp);
    assert_eq!(reads(&d), Text::PlayingIs.with("Empty"));
    assert!(d.playing_pad().is_some());
    d.tap(Text::Stop.name());
    d.hear(128);
    assert!(!d.shows(Text::Playback.name()));
}

#[test]
fn an_armed_count_in_ends_when_the_engines_clock_plays() {
    let mut d = Driver::new();
    d.app.transport(Input::Arm(true));
    d.app.transport(Input::PlayPause);
    d.frame(Vec::new());
    let state = |d: &Driver| d.app.session().transport().state();
    assert_eq!(state(&d), State::CountingIn);
    d.app.clock(4_800, 48_000.0, false);
    assert_eq!(state(&d), State::CountingIn, "the engine is still counting");
    d.app.clock(96_000, 48_000.0, true);
    assert_eq!(state(&d), State::Playing);
}

/// The wheel steps a fader, up or right raising it; a drag in the middle
/// of a turn takes the fader over as its own undo step.
#[test]
fn the_wheel_steps_a_fader_and_a_drag_takes_over() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let at = d.centre(&label);
    let before = d.mixer("ch1_gain");
    d.wheel(at, vec2(0.0, -40.0));
    let down = d.mixer("ch1_gain");
    assert!(down < before, "{before} → {down}");
    d.wheel(at, vec2(-80.0, 0.0));
    let right = d.mixer("ch1_gain");
    assert!(right > before, "{before} → {right}");

    d.drag(&label, -120.0);
    assert!(d.mixer("ch1_gain") < down - 1.0, "the drag moved it");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), right.to_bits(), "the drag");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits(), "the turn");
}

/// D2: the newest finger on a fader takes over from where it stands, with
/// no jump; the earlier one goes idle; the whole hold is one step. A tap
/// that does not move leaves no step at all.
#[test]
fn pattern_d2_a_second_finger_takes_over_a_fader_in_one_step() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let at = d.centre(&label);
    d.fingers(&[(10, Phase::Down, at)]);
    d.fingers(&[(10, Phase::Up, at)]);
    assert!(!d.can_undo(), "a tap changes nothing");

    let before = d.mixer("ch1_gain");
    d.fingers(&[(10, Phase::Down, at)]);
    d.fingers(&[(10, Phase::Move, at + vec2(-40.0, 0.0))]);
    let first = d.mixer("ch1_gain");
    assert!(first < before - 1.0, "{before} → {first}");
    d.fingers(&[(11, Phase::Down, at + vec2(30.0, 0.0))]);
    assert_eq!(d.mixer("ch1_gain").to_bits(), first.to_bits(), "no jump");
    d.fingers(&[
        (10, Phase::Move, at + vec2(-90.0, 0.0)),
        (11, Phase::Move, at + vec2(50.0, 0.0)),
    ]);
    let second = d.mixer("ch1_gain");
    assert!(
        second > first,
        "the newest finger drives: {first} → {second}"
    );
    d.fingers(&[
        (11, Phase::Up, at),
        (10, Phase::Move, at + vec2(-120.0, 0.0)),
    ]);
    assert_eq!(
        d.mixer("ch1_gain").to_bits(),
        second.to_bits(),
        "the earlier finger stays idle until it lifts"
    );
    d.fingers(&[(10, Phase::Up, at)]);
    d.tap("Undo");
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
    assert!(!d.can_undo(), "one step");
}

/// D2: fingers on two faders move both at once, each its own step.
#[test]
fn pattern_d2_two_faders_move_at_once() {
    let mut d = Driver::in_mixer();
    let bass = d.track("Bass");
    let (a, b) = (d.centre(&d.level(0)), d.centre(&d.level(bass)));
    let before = (d.mixer("ch1_gain"), d.mixer("ch2_gain"));
    d.fingers(&[(10, Phase::Down, a), (11, Phase::Down, b)]);
    for k in 1..=4 {
        let dx = 10.0 * k as f32;
        d.fingers(&[
            (10, Phase::Move, a + vec2(-dx, 0.0)),
            (11, Phase::Move, b + vec2(dx, 0.0)),
        ]);
    }
    d.fingers(&[(10, Phase::Up, a), (11, Phase::Up, b)]);
    assert!(d.mixer("ch1_gain") < before.0 && d.mixer("ch2_gain") > before.1);
    d.tap("Undo");
    d.tap("Undo");
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.0.to_bits());
    assert_eq!(d.mixer("ch2_gain").to_bits(), before.1.to_bits());
}

/// D2: when the system takes a finger, or the window loses the focus, the
/// fader goes back to where the finger found it and no step remains.
#[test]
fn pattern_d2_a_cancelled_finger_puts_the_fader_back() {
    let mut d = Driver::in_mixer();
    let at = d.centre(&d.level(0));
    let before = d.mixer("ch1_gain");
    d.fingers(&[
        (10, Phase::Down, at),
        (10, Phase::Move, at + vec2(-60.0, 0.0)),
    ]);
    assert!(d.mixer("ch1_gain") < before - 1.0);
    d.fingers(&[(10, Phase::Cancel, at)]);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
    assert!(!d.can_undo());

    d.down(at);
    d.moved(at + vec2(-60.0, 0.0));
    d.frame(vec![Event::WindowFocused(false)]);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
    d.moved(at + vec2(-90.0, 0.0));
    d.up(at);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits(), "spent");
    assert!(!d.can_undo());
}

/// A screen reader steps a fader along its travel and sets it outright.
#[test]
fn a_screen_reader_moves_a_fader() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let before = d.mixer("ch1_gain");
    d.assist(&label, Action::Increment, None);
    let up = d.mixer("ch1_gain");
    assert!(up > before && up - before < 1.0, "{before} → {up}");
    d.assist(
        &label,
        Action::SetValue,
        Some(ActionData::NumericValue(-12.0)),
    );
    assert_eq!(d.mixer("ch1_gain"), -12.0);
    d.frame(Vec::new());
    assert_eq!(d.node(&label).numeric_value(), Some(-12.0));
}

/// Every control a finger can reach is at least the tokens' least target
/// across and down.
#[test]
fn every_control_takes_a_finger() {
    let d = Driver::new();
    let least = Tokens::built_in(STUDIO).expect("tokens").sizes.touch_min;
    let mut seen = 0;
    for (_, node) in d
        .nodes
        .iter()
        .filter(|(_, n)| n.supports_action(Action::Focus))
    {
        let b = node.bounds().expect("a control has bounds");
        let (w, h) = (b.width() as f32, b.height() as f32);
        assert!(w >= least && h >= least, "{:?} is {w} by {h}", d.name(node));
        seen += 1;
    }
    assert!(seen >= 10, "{seen} controls");
    // One owner per finger: no two controls share a point.
    let controls: Vec<_> = (d.nodes.iter().map(|(_, n)| n))
        .filter(|n| n.supports_action(Action::Focus))
        .map(|n| (d.name(n), n.bounds().expect("bounds")))
        .collect();
    for (i, (a, ra)) in controls.iter().enumerate() {
        for (b, rb) in &controls[i + 1..] {
            let inter = ra.intersect(*rb);
            assert!(
                inter.width() <= 0.0 || inter.height() <= 0.0,
                "{a:?} overlaps {b:?}"
            );
        }
    }
}

/// D3: keys run the transport and the history, by their place on the
/// keyboard.
#[test]
fn pattern_d3_keys_play_and_undo() {
    let mut d = Driver::in_mixer();
    d.key("Space", Modifiers::NONE);
    assert!(d.playing() && d.engine.playing(), "Space plays");
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing(), "and pauses");
    let kick = d.track("Kick");
    d.drag(&d.level(kick), 30.0);
    let moved = d.mixer("ch1_gain");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(
        !d.can_undo() && d.mixer("ch1_gain") != moved,
        "the command key and Z undo"
    );
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(d.mixer("ch1_gain"), moved, "and with Shift redo");
}

/// D3: a focused control keeps the keys it presses and moves with, and a
/// field being typed in keeps every key.
#[test]
fn pattern_d3_a_focused_control_keeps_its_keys() {
    let mut d = Driver::new();
    // With the focus on Play, Space presses it once, not once for the
    // button and once for the keymap.
    d.focus_on(Text::Play.name());
    d.key("Space", Modifiers::NONE);
    assert!(d.playing(), "one press, so playing");
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing());
    // The rest stay the keymap's: Shift Space starts over, Shift M mutes
    // the selected track, Alt and the arrows move it.
    d.key("Space", Modifiers::SHIFT);
    assert!(d.playing());
    d.key("Space", Modifiers::NONE);
    let before = names(&d);
    d.key("KeyM", Modifiers::SHIFT);
    assert!(d.silent(0));
    d.key("ArrowRight", Modifiers::ALT);
    assert_eq!(names(&d)[1], before[0]);

    let mut d = Driver::new();
    d.tap("Tempo");
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing(), "Space typed into the tempo stays there");
}

/// A theme is worn by name, and a name with no theme leaves the look.
#[test]
fn a_theme_is_worn_by_name() {
    let mut d = Driver::new();
    assert!(d.app.theme(STAGE));
    d.frame(Vec::new());
    assert_eq!(d.app.tokens().theme, STAGE);
    assert!(!d.app.theme("no such theme"));
    assert_eq!(d.app.tokens().theme, STAGE);
    assert!(d.app.theme(STUDIO));
}

/// CONFU held switches full screen on its release, each hold once; a tap
/// only brings the device home.
#[test]
fn device_wordmark_hold_full_screen() {
    let mut d = Driver::new();
    let at = d.centre(Text::Confu.name());
    d.tap_at(at);
    assert_eq!(d.fulls, 0, "a tap is home");
    d.down(at);
    while d.time < 1.0 {
        d.frame(Vec::new());
    }
    assert_eq!(d.fulls, 0, "not while it is held");
    d.up(at);
    assert_eq!(d.fulls, 1);
    d.frame(Vec::new());
    assert_eq!(d.fulls, 1, "once");
}

/// The wordmark's studio switches the look and back; the page is told
/// each time, to keep it. The song is not touched.
#[test]
fn the_wordmark_switches_the_look() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    assert_eq!(d.app.tokens().theme, STUDIO);
    d.tap(Text::Studio.name());
    assert_eq!(d.app.tokens().theme, STAGE);
    d.tap(Text::Studio.name());
    assert_eq!(d.app.tokens().theme, STUDIO);
    assert_eq!(d.themes, [STAGE, STUDIO]);
    assert_eq!(*d.app.session().project(), song);
    assert!(!d.can_undo(), "a look is no edit");
}

/// CONFU brings the device home: the dot display says a greeting, which
/// a status reads out while it goes by. Stopped, the greetings come from
/// one deck, each once a round in a shuffled order; playing, from
/// another. Once it has gone by, the frames rest. The music plays on and
/// the song is not touched.
#[test]
fn home_greets_and_keeps_the_sound() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    assert_eq!(d.status(), Some(String::new()), "an idle line is not news");
    let stopped = d.greetings(&speaker::STOPPED);
    let status = d.node_reading(stopped.last().expect("a greeting"));
    assert_eq!(status.role(), Role::Status);
    assert_eq!(status.live(), Some(Live::Polite));
    assert!(
        d.again
            .is_some_and(|ms| ms <= 1000.0 / speaker::SPEED + 1e-9),
        "frames come as it goes by: {:?}",
        d.again
    );
    d.later(10_000.0);
    assert_eq!(d.status(), Some(String::new()), "gone by");

    d.tap(Text::Play.name());
    d.later(10_000.0);
    d.greetings(&speaker::PLAYING);
    d.later(10_000.0);
    assert_eq!(d.status(), Some(String::new()));
    // The frame its last wait asked for finds nothing left to move.
    d.frame(Vec::new());
    assert!(
        d.again.is_some_and(|ms| ms > 10_000.0),
        "and the frames rest till the Band"
    );
    assert!(d.playing(), "the music plays on");
    assert_eq!(*d.app.session().project(), song);
}

/// D3: keys pick views and tracks; the key list, opened from the
/// settings, moves a key from one command to another and puts every key
/// back; a second Stop cuts the tails the first let ring.
#[test]
fn keys_pick_views_and_tracks_the_keyboard_page_rebinds_and_resets_them_and_a_second_stop_silences()
{
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let (mixer, sequencer) = (Text::ShowMixer.name(), Text::ShowSequencer.name());
    d.key("W", Modifiers::NONE);
    assert!(d.on(mixer), "W shows the mixer");
    d.key("Q", Modifiers::NONE);
    assert!(d.on(sequencer), "Q the sequencer");
    d.key("2", Modifiers::NONE);
    let second = d.app.session().project().tracks()[1].seq;
    assert_eq!(d.app.session().selection().track(), Some(second));

    d.key("Space", Modifiers::NONE);
    assert!(d.playing());
    let beat = d.sixteenth() * 4;
    assert!(d.hear(beat) > 0.0);
    d.tap(Text::Stop.name());
    assert!(!d.playing());
    assert!(d.hear(128) > 0.0, "a tail rings on after the first Stop");
    d.tap(Text::Stop.name());
    assert_eq!(d.said().as_deref(), Some(Text::SoundOff.name()));
    assert_eq!(d.hear(beat), 0.0, "the second cuts it");

    // U opens the settings, and its Keyboard key the key list.
    d.key("U", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::Keyboard.name());
    d.frame(Vec::new());
    d.tap("Mixer: W. Change");
    d.frame(Vec::new());
    assert!(d.shows("Mixer: Press a key. Change"));
    d.key("Q", Modifiers::NONE);
    assert_eq!(d.said().as_deref(), Some("Mixer: Q, taken from Sequencer"));
    assert!(d.shows("Mixer: Q. Change") && d.shows("Sequencer: no key. Change"));
    // A note key stays the notes'; Escape stops listening.
    d.tap("Mixer: Q. Change");
    d.key("Z", Modifiers::NONE);
    assert_eq!(d.said().as_deref(), Some("Z is kept for playing"));
    d.tap("Mixer: Q. Change");
    d.key("Escape", Modifiers::NONE);
    assert!(d.shows("Mixer: Q. Change"), "Escape keeps the key");
    // Escape again goes back to the settings, then closes them.
    d.key("Escape", Modifiers::NONE);
    assert!(d.shows(Text::StatusOnScreen.name()));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(Text::StatusOnScreen.name()));
    d.key("Q", Modifiers::NONE);
    assert!(d.on(mixer), "Q shows the mixer now");
    let kept = d.kept.last().expect("the keys kept").clone();
    assert!(kept.contains(r#""Show(Mixer)":["KeyQ"]"#), "{kept}");

    // A later visit keeps them, and Reset keys puts them back.
    let mut next = Driver::sized(vec2(1440.0, 900.0));
    next.app.settings(&kept);
    next.key("Q", Modifiers::NONE);
    assert!(next.on(mixer));
    next.key("U", Modifiers::NONE);
    next.frame(Vec::new());
    next.tap(Text::Keyboard.name());
    next.frame(Vec::new());
    next.tap(Text::ResetKeys.name());
    next.frame(Vec::new());
    assert!(next.shows("Mixer: W. Change") && next.shows("Sequencer: Q. Change"));
    assert_eq!(
        next.kept.last().map(String::as_str),
        Some(r#"{"version":1,"status":true,"click":false}"#)
    );
}

/// D4: CONFU brings the device home from wherever it was: the sequencer
/// back on show, both side panels shut, the music playing on.
#[test]
fn home_shows_the_sequencer_with_the_panels_shut() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let (instrument, rack) = (Text::InstrumentPanel.name(), Text::EffectsRack.name());
    d.tap(Text::Play.name());
    d.tap(Text::ShowMixer.name());
    d.tap(Text::InstrumentKey.name());
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    assert!(d.on(Text::ShowMixer.name()), "the mixer on show");
    assert!(d.shows(instrument) && d.shows(rack));

    d.tap(Text::Confu.name());
    d.frame(Vec::new());
    assert!(d.on(Text::ShowSequencer.name()), "the sequencer again");
    assert!(!d.shows(instrument) && !d.shows(rack), "both panels shut");
    assert!(d.playing(), "the music plays on");
}

/// Home lets go of the focus, so the keys go back to the device.
#[test]
fn home_lets_go_of_the_focus() {
    let mut d = Driver::new();
    d.focus_on(Text::Confu.name());
    d.key("Space", Modifiers::NONE);
    let said = d.status().expect("a status");
    assert!(
        speaker::STOPPED.iter().any(|t| t.name() == said),
        "the key pressed CONFU: {said:?}"
    );
    d.key("Space", Modifiers::NONE);
    assert!(d.playing(), "Space is the device's again");
}

/// The dot display says the tempo as the music starts and stops, from
/// the keys or the page's media keys alike.
#[test]
fn the_dot_display_says_play_and_stop() {
    let mut d = Driver::new();
    let session = d.app.session();
    let tempo = (session.project().song(session.cue().song))
        .expect("a song")
        .tempo;
    let (play, stop) = (
        Text::PlayAt.with(tempo.round()),
        Text::StopAt.with(tempo.round()),
    );
    d.tap(Text::Play.name());
    d.frame(Vec::new());
    assert_eq!(d.status(), Some(play.clone()));
    d.later(500.0);
    assert_eq!(d.status(), Some(play), "while it goes by");
    d.app.transport(Input::Stop);
    d.frame(Vec::new());
    assert_eq!(d.status(), Some(stop));
}

/// The engine's load shows small on the screen, in whole percent, while
/// its host reports it, and goes once the reports stop.
#[test]
fn settings_cpu_indicator_reads_the_engines_load() {
    let mut d = Driver::new();
    let cpu = |d: &Driver| {
        (d.nodes.iter().map(|(_, n)| n))
            .find(|n| d.name(n).as_deref() == Some(Text::Cpu.name()))
            .map(|n| (n.role(), n.value().map(str::to_owned), n.numeric_value()))
    };
    assert_eq!(cpu(&d), None, "no engine, no figure");
    let status = Status {
        load: 0.424,
        steady: 0.204,
        ..Status::default()
    };
    d.app.status(status, d.time * 1000.0);
    d.frame(Vec::new());
    assert_eq!(
        cpu(&d),
        Some((Role::Meter, Some("20%".to_owned()), Some(20.0))),
        "the steady load, not the held peak"
    );
    assert!(
        d.again.is_some_and(|ms| ms <= 1000.0),
        "a frame comes to take it away"
    );
    d.later(1000.0);
    assert_eq!(cpu(&d), None, "an engine that stopped reporting");
}

/// The gear opens Settings over the device. Their switch takes the
/// engine's load off the screen, and the page is told to keep it for the
/// next visit, which starts with it off.
#[test]
fn settings_gear_opens_a_sheet_whose_switch_hides_the_cpu_figure() {
    let mut d = Driver::new();
    let report = |d: &mut Driver| {
        let status = Status {
            load: 0.424,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.frame(Vec::new());
    };
    report(&mut d);
    assert!(d.shows(Text::Cpu.name()));
    assert!(!d.shows(Text::StatusOnScreen.name()), "closed at start");
    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(d.on(Text::StatusOnScreen.name()));
    d.tap(Text::StatusOnScreen.name());
    assert!(!d.on(Text::StatusOnScreen.name()));
    report(&mut d);
    assert!(!d.shows(Text::Cpu.name()), "the figure is off");
    assert_eq!(d.kept, [r#"{"version":1,"status":false,"click":false}"#]);
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    assert!(!d.shows(Text::StatusOnScreen.name()), "Close closes");

    let mut next = Driver::new();
    next.app.settings(&d.kept[0]);
    report(&mut next);
    assert!(!next.shows(Text::Cpu.name()), "kept off");
    assert!(next.kept.is_empty(), "nothing changed to keep");
}

/// The page's lines show in a card at the screen's foot, whose cross
/// switches it off and keeps that. What the page told shows even then,
/// until the cross lets it go.
#[test]
fn settings_status_card_closes_and_what_was_told_still_shows() {
    let mut d = Driver::new();
    let card = |d: &mut Driver| {
        d.frame(Vec::new());
        d.shows(Text::CloseStatus.name())
    };
    assert!(!card(&mut d), "nothing said, no card");
    d.app.note(u32::from(note::MIDI), "MIDI: Keys.".to_owned());
    assert!(card(&mut d));
    d.tap(Text::CloseStatus.name());
    assert!(!card(&mut d), "the cross closes it");
    assert_eq!(d.kept, [r#"{"version":1,"status":false,"click":false}"#]);
    d.app
        .note(u32::from(note::STATE), "Playing at 1.1.".to_owned());
    assert!(!card(&mut d), "the status stays off");
    d.app
        .note(u32::from(note::TOLD), "The audio stopped.".to_owned());
    assert!(card(&mut d), "what the page tells still shows");
    d.tap(Text::CloseStatus.name());
    assert!(!card(&mut d), "until the cross lets it go");
}

/// The card stays as tall as its cross, two lines, however many lines
/// the page says; the wheel scrolls the rest through it, taking the CPU
/// figure's line out of view, and a drag brings it back.
#[test]
fn settings_status_card_shows_two_lines_and_scrolls_the_rest() {
    let mut d = Driver::new();
    let tall = |d: &mut Driver| {
        d.frame(Vec::new());
        let b = d.node(Text::StatusLines.name()).bounds().expect("bounds");
        b.y1 - b.y0
    };
    let status = Status {
        load: 0.3,
        ..Status::default()
    };
    d.app.status(status, d.time * 1000.0);
    d.app.note(u32::from(note::MIDI), "MIDI: Keys.".to_owned());
    let two = tall(&mut d);
    for (slot, said) in [
        (note::PRESS, "Press to sound: 19 ms."),
        (note::ENGINE, "Engine: 48 kHz."),
        (note::HOST, "Host: ready."),
    ] {
        d.app.note(u32::from(slot), said.to_owned());
    }
    assert_eq!(tall(&mut d), two, "five lines, still two tall");
    let read = d.node(Text::StatusLines.name()).value().unwrap_or_default();
    assert!(
        read.contains("Host: ready."),
        "a screen reader reads every line"
    );
    assert!(d.shows(Text::Cpu.name()));

    let close = d.node(Text::CloseStatus.name()).bounds().expect("bounds");
    let at = pos2(close.x0 as f32 - 80.0, ((close.y0 + close.y1) / 2.0) as f32) * d.scale();
    d.wheel(at, vec2(0.0, -1000.0));
    d.frame(Vec::new());
    assert!(
        !d.shows(Text::Cpu.name()),
        "the wheel scrolls its line away"
    );
    d.down(at);
    for k in 1..=8 {
        d.moved(at + vec2(0.0, 1000.0 * k as f32 / 8.0));
    }
    d.up(at + vec2(0.0, 1000.0));
    d.frame(Vec::new());
    assert!(d.shows(Text::Cpu.name()), "a drag down brings it back");

    assert!(!d.on(Text::AllStatus.name()));
    d.tap(Text::AllStatus.name());
    assert!(d.on(Text::AllStatus.name()));
    let grown = tall(&mut d);
    assert!(
        grown > two * 2.0,
        "grown to all five lines: {grown} against {two}"
    );
    d.tap(Text::AllStatus.name());
    assert_eq!(tall(&mut d), two, "and back to two");
}

/// Settings switches a screen reader's touch through the web mirror, and
/// the page's hidden button does the same; both are kept (pattern.D6).
#[test]
fn settings_switch_the_screen_reader() {
    let mut d = Driver::new();
    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(!d.on(Text::ScreenReader.name()), "off at start");
    d.tap(Text::ScreenReader.name());
    assert!(d.on(Text::ScreenReader.name()));
    assert_eq!(
        d.kept,
        [r#"{"version":1,"status":true,"click":false,"reader":true}"#]
    );
    d.app.reader(false);
    d.frame(Vec::new());
    assert!(
        !d.on(Text::ScreenReader.name()),
        "the page's button turns it off"
    );
    assert_eq!(d.kept.len(), 2);
    d.app.reader(false);
    d.frame(Vec::new());
    assert_eq!(d.kept.len(), 2, "no change, nothing to keep");
}

/// Settings recolours the device from the 64 palette colours, one set
/// over both themes: a pick is kept in the settings, text on a recoloured
/// pad wears the ink that stands out, and Reset brings the theme's own
/// back. Theme and Motion are keys of their own.
#[test]
fn settings_recolour_the_device_over_both_themes() {
    let mut d = Driver::new();
    let studio = d.app.tokens().colours.clone();
    // A sheet sizes itself unseen in its first frame.
    let open = |d: &mut Driver, label: &str| {
        d.tap(label);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    open(&mut d, Text::ShowSettings.name());
    open(&mut d, Text::Colours.name());
    d.tap(Text::ColourPads.name());
    d.frame(Vec::new());
    d.tap("abyss");
    let pads = d.app.tokens().colours.pad;
    let abyss = d.app.tokens().palette[39];
    assert_eq!(pads, abyss, "the pads wear the pick");
    assert_ne!(pads, studio.pad);
    let ink = d.app.tokens().colours.pad_ink;
    assert!(pads.contrast(ink) >= 4.5, "the ink stands out on it");
    assert_eq!(
        d.kept.last().map(String::as_str),
        Some(r#"{"version":1,"status":true,"click":false,"colours":{"pads":"pal-abyss"}}"#)
    );

    d.app.theme("stage");
    assert_eq!(d.app.tokens().colours.pad, abyss, "over Stage too");
    assert_ne!(d.app.tokens().colours.surface, studio.surface);
    d.app.theme("studio");

    let mut again = Driver::new();
    again.app.settings(d.kept.last().expect("kept"));
    assert_eq!(again.app.tokens().colours.pad, abyss, "read back");

    d.tap(Text::ResetColours.name());
    assert_eq!(d.app.tokens().colours, studio, "the theme's own");

    open(&mut d, Text::Close.name());
    d.tap(&format!(
        "{}: {}",
        Text::Motion.name(),
        Text::MotionSystem.name()
    ));
    assert!(
        d.kept
            .last()
            .is_some_and(|k| k.ends_with(r#""motion":"less"}"#))
    );
    d.tap(&format!(
        "{}: {}",
        Text::Theme.name(),
        Text::ThemeStudio.name()
    ));
    assert_eq!(d.app.tokens().theme, "stage");
}

/// A hold on the gear opens the stats, a tap Settings. The stats read the
/// engine's report, count what went wrong, and time the interface's
/// frames while they are open.
#[test]
fn settings_gear_held_opens_the_stats() {
    let mut d = Driver::new();
    let report = |d: &mut Driver| {
        let status = Status {
            load: 0.424,
            steady: 0.204,
            worst: 0.6,
            xruns: 2,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.app.work(1.5);
    };
    let gear = d.centre(Text::ShowSettings.name());
    d.down(gear);
    d.later(600.0);
    report(&mut d);
    // A sheet sizes itself unseen in its first frame.
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows(Text::Stats.name()), "a hold opens the stats");
    d.up(gear);
    d.frame(Vec::new());
    assert!(d.shows(Text::Stats.name()), "the release adds nothing");
    assert!(!d.shows(Text::StatusOnScreen.name()));
    let engine = d.node(Text::Engine.name()).value().map(str::to_owned);
    assert_eq!(engine.as_deref(), Some("Load 20%  Peak 42%  Worst 60%"));
    assert!(d.shows("Underruns: 2"), "a dropout counts");
    assert!(d.shows("Late events: 0"));
    // Press to sound, as the page times it (input.press-to-sound.devices).
    assert!(d.shows("Press to sound: --"), "no press yet");
    for ms in [30.0, 44.0, 37.0] {
        d.app.press(ms, true);
    }
    d.frame(Vec::new());
    assert!(d.shows("Press to sound: 37 ms (30-44)"));
    d.app.press(8.0, false);
    d.frame(Vec::new());
    assert!(d.shows("Press to sound: >= 8 ms"), "a floor says so");
    report(&mut d);
    d.idle(500.0);
    let frames = d.node(Text::Interface.name()).value().map(str::to_owned);
    assert_eq!(frames.as_deref(), Some("60 fps  1.5 ms"));
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    assert!(!d.shows(Text::Stats.name()), "Close closes");

    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::StatusOnScreen.name()), "a tap opens Settings");
    assert!(!d.shows(Text::Stats.name()));
}

/// Under a sheet the device waits: Tab goes round the sheet's keys only,
/// and a tap beside the sheet closes it and reaches nothing under it. U
/// opens and closes it, and Escape closes it.
#[test]
fn settings_sheet_keeps_the_device_under_it_waiting() {
    let mut d = Driver::new();
    let play = d.centre(Text::Play.name());
    d.key("KeyU", Modifiers::NONE);
    // A sheet sizes itself unseen in its first frame.
    d.frame(Vec::new());
    assert!(d.shows(Text::StatusOnScreen.name()), "U opens");
    let mut met = Vec::new();
    for _ in 0..8 {
        d.key("Tab", Modifiers::NONE);
        let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
        met.push(focused.and_then(|(_, n)| d.name(n)).unwrap_or_default());
    }
    assert_eq!(
        met,
        [
            "Close",
            "Status on screen",
            "Screen reader",
            "Theme: Studio",
            "Motion: As system",
            "Colours",
            "Keyboard",
            "Preview screensaver"
        ]
    );
    d.tap_at(play);
    d.frame(Vec::new());
    assert!(!d.playing(), "the tap never reached Play");
    assert!(
        !d.shows(Text::StatusOnScreen.name()),
        "a tap beside it closes it"
    );
    d.key("KeyU", Modifiers::NONE);
    d.key("KeyU", Modifiers::NONE);
    assert!(!d.shows(Text::StatusOnScreen.name()), "U closes");
    d.key("KeyU", Modifiers::NONE);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(Text::StatusOnScreen.name()), "Escape closes");
    d.tap(Text::Play.name());
    assert!(d.playing(), "the device works again");
}

/// What the Band's widget says under it: the tip showing.
fn tip(d: &Driver) -> Option<String> {
    let node = (d.nodes.iter().map(|(_, n)| n))
        .find(|n| d.name(n).as_deref() == Some(Text::WakeScreen.name()))?;
    node.description().map(str::to_owned)
}

/// Every vertex the last frame painted, summed: it moves when anything
/// drawn moves.
fn drawn(d: &Driver) -> f64 {
    (d.painted.iter())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .flat_map(|m| &m.vertices)
        .map(|v| f64::from(v.pos.x) * 3.0 + f64::from(v.pos.y))
        .sum()
}

/// Plays on for `ms` as a host does, the engine reporting twice a second.
fn play_for(d: &mut Driver, ms: f64) {
    for _ in 0..(ms / 500.0).round() as usize {
        d.time += 0.5 - 1.0 / 60.0;
        d.hear(24_000);
    }
}

/// Opens the settings and previews the screensaver from there.
fn preview(d: &mut Driver) {
    d.key("KeyU", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::PreviewScreensaver.name());
    d.frame(Vec::new());
}

/// Thirty seconds with no hands on the device, sixty while it plays, the
/// Band takes the glass with a tip under it, a new one every eight
/// seconds: how to start, stopped; what to try, playing. Its members move
/// on their own. Any input wakes the screen, and waking never stops the
/// music; Escape on the Band hands the keyboard to the wheel's bank.
#[test]
fn the_screensaver_teaches_stopped_and_playing_and_wakes_without_stopping() {
    let mut d = Driver::new();
    let wake = Text::WakeScreen.name();
    d.later(29_000.0);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "not yet");
    d.later(1_500.0);
    d.frame(Vec::new());
    assert!(d.shows(wake), "thirty seconds stopped");
    assert_eq!(tip(&d).as_deref(), Some(Text::TipPad.name()));
    assert_eq!(d.again, Some(0.0), "the Band moves");
    let before = drawn(&d);
    d.later(1_000.0);
    assert!((drawn(&d) - before).abs() > 1.0, "and something moved");
    d.later(8_000.0);
    d.frame(Vec::new());
    assert_eq!(
        tip(&d).as_deref(),
        Some(Text::TipShape.name()),
        "eight seconds a tip"
    );
    // Held still, it waits for the next tip.
    d.app.motion(true, d.time * 1000.0);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.again.is_some_and(|ms| ms > 1_000.0), "{:?}", d.again);
    d.app.motion(false, d.time * 1000.0);
    // Any key wakes it.
    d.key("ArrowDown", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "a key wakes it");
    // Previewed from the settings, it has the keyboard; Escape wakes it
    // and the wheel's bank has it.
    preview(&mut d);
    assert!(d.shows(wake), "Preview shows it");
    assert!(
        !d.shows(Text::StatusOnScreen.name()),
        "and shuts the settings"
    );
    assert_eq!(d.focused().as_deref(), Some(wake));
    assert_eq!(
        tip(&d).as_deref(),
        Some(Text::TipPad.name()),
        "from the first tip"
    );
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "Escape wakes it");
    let bank = d.focused().expect("a focused control");
    assert!(bank.ends_with(" bank"), "{bank}");
    assert_eq!(d.node(&bank).is_selected(), Some(true), "the showing bank");
    // Playing, it waits sixty seconds and teaches what to try.
    d.tap(Text::Play.name());
    assert!(d.playing());
    play_for(&mut d, 58_000.0);
    assert!(!d.shows(wake), "a minute while playing");
    play_for(&mut d, 3_000.0);
    d.frame(Vec::new());
    assert!(d.shows(wake), "a minute while playing");
    assert_eq!(tip(&d).as_deref(), Some(Text::TipShare.name()));
    // Beside the Band, a click wakes it, and the music plays on.
    let corner = d.node(wake).bounds().expect("bounds");
    let corner = pos2(corner.x0 as f32 + 4.0, corner.y0 as f32 + 4.0) * d.scale();
    d.tap_at(corner);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "a click wakes it");
    assert!(d.playing(), "and the music plays on");
}

/// A tap on a member of the Band wakes the screen on that member's
/// track: the track is selected, the dot display names it, and an ember
/// ring goes out from the tap and fades.
#[test]
fn tapping_a_band_member_wakes_the_screen_on_its_track() {
    let mut d = Driver::new();
    preview(&mut d);
    let wake = Text::WakeScreen.name();
    let tracks = d.app.session().project().tracks().to_vec();
    assert_eq!(tracks.len(), 7);
    // The middle member, the fourth of seven, stands at the middle.
    let band = d.node(wake).bounds().expect("bounds");
    let at = pos2(
        (band.x0 + band.x1) as f32 / 2.0,
        (band.y0 + 0.6 * (band.y1 - band.y0)) as f32,
    ) * d.scale();
    let embers = |d: &Driver| {
        (d.painted.iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .flat_map(|m| &m.vertices)
            .filter(|v| {
                let [r, g, b, a] = v.color.to_array().map(f32::from);
                // The ring's ember, faded: red, a quarter as green, half
                // that blue.
                a > 8.0 && r > 8.0 && (g / r - 0.267).abs() < 0.03 && (b / r - 0.133).abs() < 0.03
            })
            .count()
    };
    d.tap_at(at);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "the tap wakes it");
    let picked = d.app.session().selection().track();
    assert_eq!(picked, Some(tracks[3].seq), "on the middle member's track");
    let named = format!("{} UP FRONT", tracks[3].name.to_uppercase());
    assert_eq!(named, "HAT UP FRONT");
    assert_eq!(d.said().as_deref(), Some(named.as_str()));
    assert!(embers(&d) > 0, "a ring goes out");
    d.later(500.0);
    assert_eq!(embers(&d), 0, "and fades");
}

/// A press sliding left along the dot display undoes a step each 48
/// pixels, right redoes, as it goes, and sounds nothing; a tap plays the
/// focused track for a tap's length: a drum track's voice, a melodic
/// track's picked note or its root.
#[test]
fn the_dot_display_slides_through_the_history_and_a_tap_plays_the_track() {
    let mut d = Driver::in_mixer();
    let names: Vec<String> = (d.app.session().project().tracks()[..3].iter())
        .map(|t| t.name.clone())
        .collect();
    let mut songs = vec![d.app.session().project().clone()];
    for name in &names {
        d.tap(&format!("{name} mute"));
        songs.push(d.app.session().project().clone());
    }
    let display = Text::DotDisplay.name();
    d.drag(display, -100.0);
    assert!(*d.app.session().project() == songs[1], "two steps back");
    d.drag(display, 50.0);
    assert!(*d.app.session().project() == songs[2], "one forward");
    d.drag(display, 40.0);
    assert!(*d.app.session().project() == songs[2], "too short a slide");
    assert!(d.sent().is_empty(), "no slide sounds");
    assert!(d.hear(4800) < 1e-6, "nor does the engine");

    let played = confu_app::play::PLAYED as f32;
    let instrument = |d: &Driver, name: &str| {
        let project = d.app.session().project();
        let track = &project.tracks()[d.track(name)];
        let slot = confu_song::slot_of(project, track.target).expect("a slot");
        (u16::try_from(slot).expect("a slot"), track.clone())
    };
    d.focus_track("Kick");
    let (slot, kick) = instrument(&d, "Kick");
    let voice = kick.voice().expect("a drum track") as f32;
    d.tap(display);
    assert_eq!(d.sent(), [(slot, true, voice, played)]);
    assert!(d.hear(4800) > 0.01, "the engine plays it");
    d.idle(200.0);
    assert_eq!(d.sent(), [(slot, false, voice, 0.0)], "a tap's length");

    d.focus_track("Bass");
    let (slot, bass) = instrument(&d, "Bass");
    let TrackKind::Melodic { root, .. } = bass.kind else {
        panic!("the bass is melodic");
    };
    let pitch = |note: i32| (root + f64::from(note) / 12.0) as f32;
    d.tap(display);
    assert_eq!(d.sent()[0], (slot, true, pitch(0), played), "the root");
    d.idle(200.0);
    d.key("KeyQ", Modifiers::NONE);
    let pattern = d.app.session().selection().pattern();
    let sequence = (d.app.session().project().sequence(bass.seq, pattern)).expect("the bass plays");
    let (step, note) = (sequence.steps[..16].iter().enumerate())
        .find_map(|(n, s)| Some((n, s.as_ref()?.note.filter(|&n| n != 0)?)))
        .expect("a note off the root");
    let pad = d.pad(step);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    assert_eq!(d.picks(), [step]);
    d.sent();
    d.tap(display);
    assert_eq!(d.sent(), [(slot, true, pitch(note), played)], "the pick's");
}

/// D4: the device fits the window. The zoom keys move in and out about
/// its centre; Fit, the fit key and CONFU bring it back. The view is no
/// edit.
#[test]
fn pattern_d4_the_device_zooms_and_comes_back_to_fit() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    let fitted = d.scale();
    let fit = Text::Fit.name();
    assert!(!d.shows(fit), "no Fit at fit");
    let play = d.centre(Text::Play.name());
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!((d.scale() / fitted - 1.25).abs() < 1e-4, "{}", d.scale());
    let centre = (d.window / 2.0).to_pos2();
    let moved = d.centre(Text::Play.name()) - centre;
    assert!(
        (moved - (play - centre) * 1.25).length() < 0.5,
        "about the centre"
    );
    assert!(d.shows(fit));
    d.key("Minus", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!((d.scale() - fitted).abs() < 1e-4);
    assert!(!d.shows(fit));
    for back in [0, 1, 2] {
        d.key("Equal", Modifiers::COMMAND);
        d.key("Equal", Modifiers::COMMAND);
        d.frame(Vec::new());
        assert!(d.scale() > fitted * 1.5);
        match back {
            0 => d.tap(fit),
            1 => d.key("Digit0", Modifiers::COMMAND),
            _ => {
                // The wordmark is above the window: a plain wheel no
                // control takes brings the device's top down to it, drawn
                // from the next frame.
                d.frame(vec![Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, 1000.0),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                }]);
                d.frame(Vec::new());
                assert!(d.centre(Text::Confu.name()).y > 0.0);
                d.tap(Text::Confu.name());
            }
        }
        d.frame(Vec::new());
        assert!((d.scale() - fitted).abs() < 1e-4, "back {back}");
        assert!((d.centre(Text::Play.name()) - play).length() < 0.01);
        assert!(!d.shows(fit));
    }
    assert_eq!(*d.app.session().project(), song);
    assert!(!d.can_undo(), "a view is no edit");
}

/// D4: zoomed in, a drag on the bench pans and a double tap there fits,
/// and fitted, zooms in; a drag that starts on a key leaves the view
/// alone, a key's double tap is the key's, and a drag is no tap.
#[test]
fn pattern_d4_the_bench_pans_and_a_double_tap_fits_or_zooms_in() {
    let mut d = Driver::new();
    let fitted = d.scale();
    d.key("Equal", Modifiers::COMMAND);
    let play = d.centre(Text::Play.name());
    // Left of the device, which reaches past the window's top and bottom.
    let bench = pos2(40.0, d.window.y / 2.0);
    d.down(bench);
    for k in 1..=5 {
        d.moved(bench + vec2(0.0, 10.0 * k as f32));
    }
    d.up(bench + vec2(0.0, 50.0));
    d.frame(Vec::new());
    let panned = d.centre(Text::Play.name());
    assert!(
        (panned - play - vec2(0.0, 50.0)).length() < 0.5,
        "{panned:?} from {play:?}"
    );
    let undo = d.centre(Text::Undo.name());
    assert!(undo.y > 0.0, "on screen");
    d.down(undo);
    d.moved(undo + vec2(30.0, 30.0));
    d.up(undo + vec2(30.0, 30.0));
    d.frame(Vec::new());
    assert!(
        (d.centre(Text::Play.name()) - panned).length() < 0.01,
        "a key holds its finger"
    );
    d.down(bench);
    d.moved(bench + vec2(0.0, 20.0));
    d.up(bench + vec2(0.0, 20.0));
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "a drag then a tap is no double tap");
    d.idle(400.0);
    d.tap_at(bench);
    d.idle(400.0);
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "taps apart are no double tap");
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!((d.scale() - fitted).abs() < 1e-4, "a double tap fits");
    d.idle(400.0);
    let undo = d.centre(Text::Undo.name());
    d.tap_at(undo);
    d.tap_at(undo);
    d.frame(Vec::new());
    assert!(
        (d.scale() - fitted).abs() < 1e-4,
        "a key's double tap is the key's"
    );
    d.idle(400.0);
    d.tap_at(bench);
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "a double tap on bare space zooms in");
}

/// The set's bar: a deck's cross asks to be pressed again before it
/// takes the deck away, and a finger elsewhere takes the question back;
/// a double tap never confirms. The plus drops the kinds of deck to add.
#[test]
fn the_bar_asks_before_it_takes_a_deck_away() {
    let mut d = Driver::new();
    // The bar's area lays itself out unseen on its first frame.
    d.frame(Vec::new());
    let (remove, confirm) = ("Remove PL-1 ·2", "Confirm delete: PL-1 ·2");
    d.tap(remove);
    d.frame(Vec::new());
    assert!(d.shows(confirm), "the cross asks");
    d.tap("GB-1 ·1");
    d.frame(Vec::new());
    assert!(
        d.shows(remove),
        "a finger elsewhere takes the question back"
    );
    d.tap(remove);
    d.frame(Vec::new());
    d.tap(confirm);
    d.frame(Vec::new());
    assert!(d.shows("PL-1 ·2"), "a double tap does not confirm");
    d.idle(400.0);
    d.tap(confirm);
    d.frame(Vec::new());
    assert!(
        !d.shows("PL-1 ·2") && !d.shows(remove),
        "the deck is gone, and the last cross"
    );
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PL-1");
    d.frame(Vec::new());
    assert!(
        d.shows("PL-1 ·2") && !d.shows("+ GB-1"),
        "PL-1 is added and the plus closes"
    );
}

/// Over a mixer narrower than the bar, the row scrolls under a sideways
/// drag, and the drag picks no tab.
#[test]
fn the_bar_scrolls_over_a_narrow_mixer() {
    let mut d = Driver::new();
    d.frame(Vec::new());
    // One deck left: the mixer has one channel.
    d.tap("Remove PL-1 ·2");
    d.frame(Vec::new());
    d.idle(400.0);
    d.tap("Confirm delete: PL-1 ·2");
    d.frame(Vec::new());
    d.tap("MX-1");
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.on("MX-1"), "the mixer is on the bench");
    let before = d.centre("MX-1").x;
    d.drag("MX-1", -120.0);
    d.frame(Vec::new());
    assert!(
        d.centre("MX-1").x < before - 60.0,
        "the row follows the drag"
    );
    assert!(d.on("MX-1"), "a drag picks no tab");
    // Back to the row's start, where GB-1's tab is in view again.
    d.drag("MX-1", 400.0);
    d.frame(Vec::new());
    d.tap("GB-1 ·1");
    d.frame(Vec::new());
    assert!(d.on("GB-1 ·1"), "a tap still picks one");
}

/// A pan moves a board-drawn face without building it again; a zoom
/// builds it once more.
#[test]
fn a_pan_moves_a_face_without_building_it_again() {
    use confu_app::product::{give, painted};
    assert!(give("pl1", include_str!("../../../assets/boards/pl1.json")));
    let controls = include_str!("../../../assets/boards/pl1-controls.json");
    assert!(give("pl1-controls", controls));
    let mut d = Driver::new();
    // The bar's area lays itself out unseen on its first frame.
    d.frame(Vec::new());
    d.tap("PL-1 ·2");
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    let built = painted();
    assert!(built > 0, "PL-1's face is drawn");
    // Left of the device, which reaches past the window's top and bottom.
    let bench = pos2(40.0, d.window.y / 2.0);
    d.down(bench);
    for k in 1..=5 {
        d.moved(bench + vec2(0.0, 10.0 * k as f32));
    }
    d.up(bench + vec2(0.0, 50.0));
    d.frame(Vec::new());
    assert_eq!(painted(), built, "a pan moves the face");
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(painted(), built + 1, "a zoom paints it afresh");
}

/// D4: two fingers on the bench pinch the device about them, the point
/// between them staying put; Ctrl and the wheel zoom about the pointer.
#[test]
fn pattern_d4_a_pinch_and_the_wheel_zoom_about_the_fingers() {
    let mut d = Driver::in_mixer();
    let fitted = d.scale();
    // On the mixer's plain lower half, about the device's middle: the
    // pads take every finger. Each step zooms half the fit again, past
    // the few zooms where the device still fits across and keeps its side
    // keys in view, which would hold it still.
    let (a, b) = (pos2(512.0, 550.0), pos2(512.0, 650.0));
    let pin = d.centre(Text::Play.name());
    d.fingers(&[(10, Phase::Down, a), (11, Phase::Down, b)]);
    for k in 1..=4 {
        let spread = 25.0 * k as f32;
        d.fingers(&[
            (10, Phase::Move, a - vec2(0.0, spread)),
            (11, Phase::Move, b + vec2(0.0, spread)),
        ]);
    }
    d.fingers(&[
        (10, Phase::Up, a - vec2(0.0, 100.0)),
        (11, Phase::Up, b + vec2(0.0, 100.0)),
    ]);
    d.frame(Vec::new());
    let zoom = d.scale() / fitted;
    assert!((zoom - 300.0 / 100.0).abs() < 1e-3, "{zoom}");
    let about = pos2(512.0, 600.0);
    let moved = d.centre(Text::Play.name()) - about;
    assert!(
        (moved - (pin - about) * zoom).length() < 1.0,
        "about the fingers"
    );

    // Off centre, though not so far that the device's edge would leave
    // more bench than the margin.
    let mut d = Driver::new();
    let at = pos2(600.0, 300.0);
    let pin = d.centre(Text::Play.name());
    let wheel = |dy| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::COMMAND,
    };
    d.frame(vec![Event::PointerMoved(at), wheel(100.0)]);
    let zoom = d.scale() / fitted;
    assert!((zoom - 1.0_f32.exp()).abs() < 1e-3, "{zoom}");
    let moved = d.centre(Text::Play.name()) - at;
    assert!(
        (moved - (pin - at) * zoom).length() < 1.0,
        "about the pointer"
    );
    d.frame(vec![wheel(-400.0)]);
    assert!((d.scale() - fitted).abs() < 1e-4, "out past fit is fit");
}

/// D4: a narrow window keeps a band below the device for Zoom in, which
/// moves in by half; Zoom in goes once the closest zoom is reached.
#[test]
fn pattern_d4_a_narrow_window_has_a_zoom_key() {
    let mut d = Driver::sized(vec2(600.0, 900.0));
    // A key's first frame only measures it.
    d.frame(Vec::new());
    let fitted = d.scale();
    let zoom_in = Text::ZoomIn.name();
    let key = d.centre(zoom_in);
    assert!(key.y > d.window.y - 52.0, "{key:?} in the band");
    let device = d.centre(Text::Confu.name());
    assert!(device.y < key.y);
    d.tap(zoom_in);
    d.frame(Vec::new());
    assert!((d.scale() / fitted - 1.5).abs() < 1e-4);
    while d.shows(zoom_in) {
        d.tap(zoom_in);
        d.frame(Vec::new());
    }
    assert!(
        (d.scale() / fitted - 4.0).abs() < 1e-4,
        "{}",
        d.scale() / fitted
    );
    assert!(!Driver::new().shows(zoom_in), "a wide window has the room");
}

/// D4: the transport keys stand down the screen's left, Play over Stop,
/// each a thumb target; the tempo sits under the screen. Play sounds on
/// the press and reads Pause while the song plays.
#[test]
fn pattern_d4_the_transport_keys_stand_down_the_screen() {
    let mut d = Driver::new();
    let bounds = |d: &Driver, label: &str| d.node(label).bounds().expect("bounds");
    let play = bounds(&d, Text::Play.name());
    let stop = bounds(&d, Text::Stop.name());
    assert!(play.height() >= 56.0 && play.width() >= 100.0, "{play:?}");
    let same = |a: f64, b: f64| (a - b).abs() < 0.01;
    assert!(
        same(play.x0, stop.x0) && same(play.width(), stop.width()),
        "one column"
    );
    assert!(same(play.height(), stop.height()), "one size");
    assert!(stop.y0 > play.y1, "Play over Stop");
    assert!(bounds(&d, Text::Tempo.name()).y0 > stop.y1 + stop.height() * 2.0);
    assert!(
        bounds(&d, Text::Confu.name()).y1 < play.y0,
        "the wordmark heads it"
    );
    let at = d.centre(Text::Play.name());
    d.down(at);
    assert!(d.playing(), "on the press");
    d.up(at);
    let named = |d: &Driver, label: &str| {
        d.nodes
            .iter()
            .any(|(_, n)| d.name(n).as_deref() == Some(label))
    };
    assert!(named(&d, Text::Pause.name()) && !named(&d, Text::Play.name()));
    d.tap(Text::Stop.name());
    assert!(!d.playing());
}

/// S1: a tap lights a dark pad and clears a lit one, each its own undo
/// step; the pad tells a screen reader whether it is on and how hard.
#[test]
fn a_tap_lights_a_pad_and_the_next_clears_it() {
    let mut d = Driver::new();
    let n = (0..16).find(|&n| !d.lit(n)).expect("a dark pad");
    let label = Text::Pad.with(n + 1);
    assert_eq!(d.node(&label).toggled(), Some(Toggled::False));
    d.tap(&label);
    assert!(d.lit(n), "lit");
    let pad = d.node(&label);
    assert_eq!(pad.toggled(), Some(Toggled::True));
    assert!(
        pad.description().is_some_and(|t| t.contains('%')),
        "{pad:?}"
    );
    // Apart, so no double tap.
    d.later(400.0);
    d.tap(&label);
    assert!(!d.lit(n), "cleared");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(d.lit(n), "each tap its own step");
}

/// S1: a double tap gives a pad the track's plain step, whatever it
/// held.
#[test]
fn a_double_tap_gives_a_pad_the_plain_step() {
    let mut d = Driver::new();
    let r = d.dark_row();
    // A quick slide lights them harder than the plain step.
    d.slide(1, &[r, r + 1]);
    let painted = d.step_at(r).expect("painted").velocity;
    let label = Text::Pad.with(r + 1);
    d.later(400.0);
    d.tap(&label);
    d.tap(&label);
    let plain = d.step_at(r).expect("on").velocity;
    assert!(plain < painted, "{plain} after {painted}");
    assert_eq!(d.step_at(r + 1).expect("left lit").velocity, painted);
}

/// S1: a slide from a dark pad lights every dark pad it crosses, and from
/// a lit pad clears every lit one, each slide one undo step.
#[test]
fn a_slide_paints_from_a_dark_pad_and_erases_from_a_lit_one() {
    let mut d = Driver::new();
    let r = d.dark_row();
    let before = d.app.session().project().clone();
    d.slide(1, &[r, r + 1, r + 2]);
    assert!((r..r + 3).all(|n| d.lit(n)), "lit along the row");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(*d.app.session().project() == before, "in one step");
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);

    d.later(400.0);
    d.slide(1, &[r + 2, r + 1, r]);
    assert!((r..r + 3).all(|n| !d.lit(n)), "cleared along the row");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!((r..r + 3).all(|n| d.lit(n)), "in one step");
}

/// S1, touch rule 1: two fingers paint at once, each its own slide, and
/// what they paint together is one undo step; a cancelled finger puts it
/// all back.
#[test]
fn two_fingers_paint_at_once_and_a_cancel_puts_it_back() {
    let mut d = Driver::new();
    let before = d.app.session().project().clone();
    let dark: Vec<usize> = (0..16).filter(|&n| !d.lit(n)).collect();
    assert!(dark.len() >= 4, "{dark:?}");
    let (a, b) = ([dark[0], dark[1]], [dark[2], dark[3]]);
    let at = |d: &Driver, n: usize| d.pad(n);
    let (a0, a1, b0, b1) = (at(&d, a[0]), at(&d, a[1]), at(&d, b[0]), at(&d, b[1]));
    d.fingers(&[(1, Phase::Down, a0), (2, Phase::Down, b0)]);
    d.fingers(&[(1, Phase::Move, a1), (2, Phase::Move, b1)]);
    d.fingers(&[(1, Phase::Up, a1)]);
    d.fingers(&[(2, Phase::Up, b1)]);
    assert!(dark[..4].iter().all(|&n| d.lit(n)), "both slides lit");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(*d.app.session().project() == before, "in one step");

    d.later(400.0);
    d.fingers(&[(3, Phase::Down, a0)]);
    d.fingers(&[(3, Phase::Move, a1)]);
    assert!(d.lit(a[1]), "while it slides");
    d.fingers(&[(3, Phase::Cancel, a1)]);
    assert!(*d.app.session().project() == before, "back");
}

/// S1: a resting finger holds and picks its pad, other fingers pick theirs
/// meanwhile; then taps add or drop pads, a double tap ends the pick, and
/// none of it changes the song.
#[test]
fn a_held_pad_picks_and_a_double_tap_ends_the_pick() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    assert_eq!(d.picks(), [0], "held");
    let other = d.pad(5);
    d.fingers(&[(2, Phase::Down, other)]);
    d.fingers(&[(2, Phase::Up, other)]);
    d.fingers(&[(1, Phase::Up, held)]);
    assert_eq!(d.picks(), [0, 5]);
    d.later(400.0);
    d.tap(&Text::Pad.with(6));
    assert_eq!(d.picks(), [0], "a tap drops a picked pad");
    d.later(400.0);
    d.tap(&Text::Pad.with(3));
    assert_eq!(d.picks(), [0, 2], "and adds one");
    d.tap(&Text::Pad.with(3));
    assert!(d.picks().is_empty(), "a double tap ends it");
    assert!(*d.app.session().project() == song, "the song stays");
}

/// Holds pad `n` with finger 1 until it picks, drags it `by` points in
/// steps, and lifts it.
fn hold_and_drag(d: &mut Driver, n: usize, by: Vec2) {
    let (at, scale) = (d.pad(n), d.scale());
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    for k in 1..=4 {
        d.fingers(&[(1, Phase::Move, at + by * scale * k as f32 / 4.0)]);
    }
    d.fingers(&[(1, Phase::Up, at + by * scale)]);
}

/// The focused track's step `n`'s pitch lock, in semitones.
fn pitch_lock(d: &Driver, n: usize) -> Option<i32> {
    let project = d.app.session().project();
    let track = &project.tracks()[d.track("Kick")];
    project.pitch_lock(track, &d.step_at(n)?)
}

/// S1: a held lit pad's drag edits its step, one undo step a drag: up and
/// down a melodic step's note along the scale or a tuned drum's pitch,
/// else its velocity; sideways the velocity, or untuned the timing. A drag
/// quickens the further it goes.
#[test]
fn a_held_pads_drag_edits_its_step() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    let before = d.step_at(0).expect("a lit kick");
    hold_and_drag(&mut d, 0, vec2(14.0, 0.0));
    assert_eq!(
        d.step_at(0).map(|s| s.velocity),
        Some(0.95),
        "a point every 1.6 points, quickened"
    );
    assert_eq!(d.said(), Some(Text::VelocitySaid.with(95)));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.step_at(0), Some(before), "one undo step");

    hold_and_drag(&mut d, 4, vec2(0.0, -27.0));
    assert_eq!(
        pitch_lock(&d, 4),
        Some(2),
        "a semitone every 18 points, quickened"
    );
    assert_eq!(pitch_lock(&d, 0), None, "the held pad's step only");

    d.focus_track("Clap");
    hold_and_drag(&mut d, 12, vec2(-8.0, 0.0));
    assert_eq!(
        d.step_at(12).map(|s| s.micro),
        Some(-0.02),
        "untuned: the timing"
    );
    hold_and_drag(&mut d, 12, vec2(0.0, -14.0));
    assert_eq!(
        d.step_at(12).map(|s| s.velocity),
        Some(0.95),
        "untuned: velocity up"
    );

    d.focus_track("Bass");
    hold_and_drag(&mut d, 0, vec2(0.0, -40.0));
    // From A along A minor: B, then C.
    assert_eq!(d.step_at(0).and_then(|s| s.note), Some(3));
    assert_eq!(d.said(), Some(Text::NoteSaid.with("C2")));
}

/// S1: while steps are picked the bar shows the held step's locks in
/// boxes in the length's place; a box turns every picked step that plays,
/// a note by one interval, and the length comes back when the pick ends.
#[test]
fn the_lock_boxes_turn_every_picked_step() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    assert!(d.shows(Text::Steps.name()) && !d.shows(Text::StepNote.name()));
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    for n in [3, 6, 1] {
        let at = d.pad(n);
        d.fingers(&[(2, Phase::Down, at)]);
        d.fingers(&[(2, Phase::Up, at)]);
    }
    d.fingers(&[(1, Phase::Up, held)]);
    assert_eq!(d.picks(), [0, 1, 3, 6]);
    d.frame(Vec::new());
    assert!(!d.shows(Text::Steps.name()));
    assert_eq!(
        d.node(Text::StepNote.name()).value(),
        Some("A1"),
        "the held step's"
    );

    d.assist(Text::StepNote.name(), Action::Increment, None);
    let notes = [0, 3, 6].map(|n| d.step_at(n).and_then(|s| s.note));
    assert_eq!(notes, [Some(1), Some(1), Some(13)], "a semitone each");
    assert!(!d.lit(1), "a dark picked step stays dark");
    let set = Some(ActionData::NumericValue(40.0));
    d.assist(Text::StepVelocity.name(), Action::SetValue, set);
    let velocities = [0, 3, 6].map(|n| d.step_at(n).map(|s| s.velocity));
    assert_eq!(velocities, [Some(0.4); 3]);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(
        d.step_at(3).map(|s| s.velocity),
        Some(0.85),
        "one undo step"
    );

    d.tap_at(held);
    d.tap_at(held);
    assert!(d.picks().is_empty());
    d.frame(Vec::new());
    assert!(d.shows(Text::Steps.name()) && !d.shows(Text::StepNote.name()));
}

/// S1: the wheel turns a lock box's picked steps a unit a notch, the
/// whole turn one undo step.
#[test]
fn the_wheel_turns_a_lock_box() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    let at = d.pad(3);
    d.fingers(&[(2, Phase::Down, at)]);
    d.fingers(&[(2, Phase::Up, at)]);
    d.fingers(&[(1, Phase::Up, held)]);
    d.frame(Vec::new());
    let velocity = |d: &Driver| [0, 3].map(|n| d.step_at(n).map(|s| s.velocity));
    let before = velocity(&d);
    let over = d.centre(Text::StepVelocity.name());
    d.wheel(over, vec2(0.0, -80.0));
    let after = velocity(&d);
    assert!(after[0] < before[0] && after[1] < before[1], "{after:?}");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(velocity(&d), before, "one undo step");
}

/// D3, S1: a focused pad takes Enter and Space, and the arrows move along
/// and across the pads.
#[test]
fn keys_and_assistive_clicks_switch_pads() {
    let mut d = Driver::new();
    d.focus_on(&Text::Pad.with(1));
    let was = d.lit(0);
    d.key("Enter", Modifiers::NONE);
    assert_ne!(d.lit(0), was, "Enter");
    d.key("ArrowRight", Modifiers::NONE);
    d.key("ArrowDown", Modifiers::NONE);
    assert_eq!(d.focused(), Some(Text::Pad.with(6)));
    let was = d.lit(5);
    d.key("Space", Modifiers::NONE);
    assert!(d.lit(5) != was && !d.playing(), "Space is the pad's");
    d.key("ArrowLeft", Modifiers::NONE);
    d.key("ArrowUp", Modifiers::NONE);
    assert_eq!(d.focused(), Some(Text::Pad.with(1)));

    let was = d.lit(2);
    d.assist(&Text::Pad.with(3), Action::Click, None);
    assert_ne!(d.lit(2), was, "a screen reader's press");
}

/// D3, S1: with nothing focused the step keys first show the cursor, then
/// move it along the track and round its ends, turning the page; Delete
/// makes the cursor's step plain again.
#[test]
fn the_step_keys_show_the_cursor_then_move_it_through_every_bar() {
    let mut d = Driver::new();
    let before = d.app.session().project().clone();
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(1)), "the cursor shows");
    assert_eq!(*d.app.session().project(), before, "and nothing changed");

    // Two keys of the player's own, which a focused pad does not keep.
    let kept = r#"{"version":1,"keys":{"PreviousStep":["Comma"],"NextStep":["Period"],"ToggleStep":["Slash"]}}"#;
    d.app.settings(kept);
    d.key("Period", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(2)));
    let was = d.lit(1);
    d.key("Slash", Modifiers::NONE);
    assert_ne!(d.lit(1), was, "the cursor's step switches");
    for _ in 0..2 {
        d.key("Comma", Modifiers::NONE);
        d.frame(Vec::new());
    }
    let (project, at) = (d.app.session().project(), d.app.session().selection());
    let sequence = project.sequence(at.track().expect("a track"), at.pattern());
    let length = sequence.expect("a sequence").length;
    assert_eq!(
        d.focused(),
        Some(Text::Pad.with(length)),
        "round to the end"
    );
    d.key("Period", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(1)), "and back");
    // The pad's own arrows go round and turn the page too.
    d.key("ArrowLeft", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(length)));
    d.key("ArrowRight", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(1)));

    if !d.lit(0) {
        d.key("Enter", Modifiers::NONE);
    }
    let plain = d.plain();
    let pad = d.pad(0);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    let over = d.centre(Text::StepVelocity.name());
    d.wheel(over, vec2(0.0, -80.0));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert_ne!(d.step_at(0), Some(plain.clone()), "a locked step");
    d.focus_on(&Text::Pad.with(1));
    d.key("Delete", Modifiers::NONE);
    assert_eq!(d.step_at(0), Some(plain), "Delete makes it plain");
}

/// S1: the step keys move the length by one and the preset keys to the
/// next of 4, 16, 32 and 64; each is one undo step, and the dot display
/// says the new length.
#[test]
fn the_length_keys_step_and_jump_to_the_presets() {
    let mut d = Driver::new();
    assert_eq!(d.length(), 16);
    d.tap(Text::StepLonger.name());
    assert_eq!(d.length(), 17);
    assert_eq!(d.said(), Some(Text::LengthSaid.with(17)));
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 32);
    d.tap(Text::LengthShorter.name());
    d.tap(Text::LengthShorter.name());
    assert_eq!(d.length(), 4);
    assert!(!d.enabled(Text::LengthShorter.name()), "no shorter preset");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 16, "one undo a key");
    let others = d.lengths();
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 32);
    let mut want = others.clone();
    want[d.track(&d.app.session().project().tracks()[0].name.clone())] = 32;
    assert_eq!(d.lengths(), want, "only the focused track");
}

/// S1: a held preset key, or Shift with a length key, sets every track.
#[test]
fn a_held_preset_sets_every_track_in_one_step() {
    let mut d = Driver::new();
    let before = d.lengths();
    let at = d.centre(Text::LengthLonger.name());
    d.down(at);
    d.later(600.0);
    let all = d.lengths();
    assert!(all.iter().all(|&l| l == 32), "{all:?}");
    assert_eq!(d.said(), Some(Text::AllLengths.with(32)));
    d.up(at);
    assert!(
        d.lengths().iter().all(|&l| l == 32),
        "the release adds nothing"
    );
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.lengths(), before, "one undo");

    d.focus_on(Text::StepShorter.name());
    d.key("Enter", Modifiers::SHIFT);
    assert!(d.lengths().iter().all(|&l| l == 15), "{:?}", d.lengths());
}

/// S1: the steps screen is a slider: a drag shows a length and sets it
/// when let go, the arrows step it by one and the page keys by a bar,
/// and a screen reader sets it.
#[test]
fn the_steps_screen_drags_and_takes_keys() {
    let mut d = Driver::new();
    let up = vec2(0.0, -80.0 * d.scale());
    d.drag_by(Text::Steps.name(), up);
    assert_eq!(d.length(), 26, "a step every eight points up");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 16, "one step");

    d.focus_on(Text::Steps.name());
    d.key("ArrowUp", Modifiers::NONE);
    assert_eq!(d.length(), 17);
    d.key("ArrowLeft", Modifiers::NONE);
    d.key("PageUp", Modifiers::NONE);
    assert_eq!(d.length(), 32);
    assert_eq!(d.focused().as_deref(), Some(Text::Steps.name()), "kept");
    d.key("PageDown", Modifiers::SHIFT);
    assert!(d.lengths().iter().all(|&l| l == 16), "{:?}", d.lengths());

    d.assist(
        Text::Steps.name(),
        Action::SetValue,
        Some(ActionData::NumericValue(48.0)),
    );
    assert_eq!(d.length(), 48);
    d.assist(Text::Steps.name(), Action::Increment, None);
    assert_eq!(d.length(), 49);
}

/// The wheel steps the steps screen a step a notch, up or right raising
/// it; the notches of one turn are one undo step, and a rest ends it.
#[test]
fn the_wheel_steps_the_steps_screen_a_turn_an_undo_step() {
    let mut d = Driver::new();
    let at = d.centre(Text::Steps.name());
    d.wheel(at, vec2(0.0, 80.0));
    assert_eq!(d.length(), 18, "two notches up");
    d.wheel(at, vec2(40.0, 0.0));
    assert_eq!(d.length(), 17, "a swipe left");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 16, "one undo step");

    d.wheel(at, vec2(0.0, 40.0));
    d.later(900.0);
    d.wheel(at, vec2(0.0, 40.0));
    assert_eq!(d.length(), 18);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 17, "a rest ends the turn");

    d.wheel_in(at, vec2(0.0, -1.0), MouseWheelUnit::Line);
    assert_eq!(d.length(), 16, "a line is a notch");
}

/// Zoomed in, the wheel over a control turns the control and leaves the
/// device where it is.
#[test]
fn the_wheel_zoomed_in_turns_a_control_before_it_pans() {
    let mut d = Driver::new();
    let fitted = d.scale();
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "zoomed in");
    let play = d.centre(Text::Play.name());
    let at = d.centre(Text::Steps.name());
    d.wheel(at, vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert_eq!(d.length(), 17);
    assert_eq!(d.centre(Text::Play.name()), play, "no pan");
}

/// S1: the dots show the track's bars; a tap, a slide, the wheel and a
/// screen reader each show another, and those past the length do not.
#[test]
fn the_bar_dots_follow_a_slide_and_the_wheel() {
    let mut d = Driver::new();
    assert!(!d.enabled(&Text::Bar.with(2)), "past the length");
    d.tap(&Text::Bar.with(2));
    assert_eq!(d.bar(), 0);
    for _ in 0..3 {
        d.tap(Text::LengthLonger.name());
    }
    assert_eq!(d.length(), 64);
    d.tap(&Text::Bar.with(3));
    assert_eq!(d.bar(), 2);
    assert!(d.shows(&Text::Pad.with(33)), "the pads page");

    let (from, to) = (d.centre(&Text::Bar.with(1)), d.centre(&Text::Bar.with(4)));
    d.down(from);
    assert_eq!(d.bar(), 0);
    for k in 1..=6 {
        d.moved(from + (to - from) * k as f32 / 6.0);
    }
    d.up(to);
    assert_eq!(d.bar(), 3, "a slide");

    let over = d.centre(Text::Bars.name());
    let wheel = |dy: f32| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    // Turned away from the reader: back a bar, and half a notch left
    // over, the same on any screen.
    d.frame(vec![Event::PointerMoved(over), wheel(60.0)]);
    d.idle(500.0);
    assert_eq!(d.bar(), 2, "the wheel");

    d.assist(&Text::Bar.with(1), Action::Click, None);
    assert_eq!(d.bar(), 0, "a screen reader");
}

/// The factory kick plays each quarter, and every second loop a last
/// step that strikes three times: the grille rings for each status that
/// brings a hit the engine played, and for no other.
#[test]
fn the_grille_pulses_for_the_actual_hits_of_a_conditional_ratcheted_kick() {
    let mut d = Driver::new();
    let project = d.app.session().project();
    let kick = (project.tracks().iter())
        .find(|t| t.kind == TrackKind::Drum { note: 0 })
        .map(|t| confu_song::slot_of(project, t.seq).expect("a slot") as u16)
        .expect("a kick");
    let hits = |d: &Driver| {
        let mut status = Status::default();
        d.engine.playheads(&mut status.playheads);
        status.playheads.of(kick).expect("its playhead").hits
    };
    d.hear(0);
    d.tap("Play");
    let step = 48_000.0 * 60.0 / d.engine.tempo() / 4.0;
    let mut heard = 0;
    // Hears up to `steps` in, a status every 1600 frames as the host
    // reports: the kick's hits and the rings that came, and the statuses
    // that brought hits.
    let mut hear_to = |d: &mut Driver, steps: f64| {
        let (hits_before, rings_before, mut bringing) = (hits(d), d.app.pulses(), 0);
        while heard < (steps * step).round() as usize {
            let (n, before) = (((steps * step).round() as usize - heard).min(1600), hits(d));
            d.hear(n);
            heard += n;
            bringing += u64::from(hits(d) != before);
        }
        let rings = d.app.pulses() - rings_before;
        assert_eq!(rings, bringing, "a ring a status that brings hits");
        (hits(d).wrapping_sub(hits_before), rings)
    };
    assert_eq!(hear_to(&mut d, 0.5), (1, 1), "the first downbeat");
    // From just past one downbeat to just past the next.
    let laps = [1.0, 2.0, 3.0, 4.0].map(|lap| hear_to(&mut d, 16.0 * lap + 0.5));
    assert_eq!(laps.map(|(hits, _)| hits), [4, 7, 4, 7]);
    // The roll's last swung strike lands a few milliseconds before the
    // downbeat, closer than a display frame: one status can bring both.
    assert!(
        laps.iter()
            .all(|&(hits, rings)| rings + 1 >= u64::from(hits)),
        "{laps:?}"
    );
    d.tap("Pause");
    assert_eq!(hear_to(&mut d, 80.0), (0, 0), "stopped");
}

/// S1: the pad under the focused track's playhead is marked, as the
/// engine reports it; the pads follow it from bar to bar until the player
/// picks one, and pick it up again once it stops.
#[test]
fn the_pads_follow_the_playhead_until_the_player_picks_a_bar() {
    let mut d = Driver::new();
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 32);
    d.hear(0);
    assert_eq!(d.playing_pad(), None, "stopped");
    d.tap("Play");
    let step = d.sixteenth();
    d.hear(step / 2);
    assert_eq!(d.playing_pad(), Some(Text::Pad.with(1)));
    d.hear(16 * step);
    assert_eq!(d.playing_pad(), Some(Text::Pad.with(17)));
    assert_eq!(d.bar(), 1, "the pads turned with it");

    d.tap(&Text::Bar.with(1));
    d.hear(16 * step);
    assert_eq!(d.bar(), 0, "the player's pick holds");
    assert_eq!(
        d.playing_pad(),
        Some(Text::Pad.with(1)),
        "and the playhead came round"
    );
    d.hear(16 * step);
    assert_eq!((d.bar(), d.playing_pad()), (0, None), "on the other bar");

    d.tap("Pause");
    d.hear(0);
    assert_eq!(d.playing_pad(), None);
    d.tap(&Text::Bar.with(1));
    d.tap("Play");
    d.hear(step / 2);
    assert_eq!(d.bar(), 1, "playing again, the pads follow again");

    // A finger on a pad: the page never turns under it.
    let pad = d.centre(&Text::Pad.with(20));
    d.down(pad);
    d.hear(16 * step);
    assert_eq!(d.bar(), 1);
    d.up(pad);
    d.hear(0);
    assert_eq!(d.bar(), 0);
}

/// S1, C9: copy takes the shown bar of every track or the picked steps,
/// paste lands it on the shown bar, clear empties the pattern; each is
/// one undo step, and copying is not an edit.
#[test]
fn the_tools_copy_paste_and_clear_in_one_step_each() {
    let mut d = Driver::new();
    assert!(!d.enabled(Text::Paste.name()), "nothing copied yet");
    let first: Vec<_> = (0..16).map(|n| d.step_at(n)).collect();
    d.tap(Text::Copy.name());
    assert_eq!(d.said(), Some(Text::BarCopied.with(1)));
    assert!(d.enabled(Text::Paste.name()));
    assert!(!d.can_undo(), "a copy is no edit");

    d.tap(Text::LengthLonger.name());
    d.tap(&Text::Bar.with(2));
    let second: Vec<_> = (16..32).map(|n| d.step_at(n)).collect();
    d.tap(Text::Paste.name());
    assert_eq!((16..32).map(|n| d.step_at(n)).collect::<Vec<_>>(), first);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((16..32).map(|n| d.step_at(n)).collect::<Vec<_>>(), second);

    let song = d.app.session().project().clone();
    d.tap(Text::Clear.name());
    assert!((0..64).all(|n| d.step_at(n).is_none()), "the pattern");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(*d.app.session().project() == song, "one undo");

    // Picked steps copy as steps.
    d.tap(&Text::Bar.with(1));
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, held)]);
    d.tap(Text::Copy.name());
    assert_eq!(d.said(), Some(Text::StepCopied.name().to_owned()));
    // And paste from the first picked step.
    assert!(d.lit(0) && !d.lit(2));
    d.later(400.0);
    d.tap(&Text::Pad.with(3));
    d.later(400.0);
    d.tap(&Text::Pad.with(1));
    assert_eq!(d.picks(), [2]);
    d.tap(Text::Paste.name());
    assert_eq!(d.step_at(2), d.step_at(0));
}

/// S1: a track lengthened shows its later bars; shortened, the steps past
/// its end are kept, and lengthened again they come back.
#[test]
fn a_longer_track_pages_and_keeps_its_steps_when_shortened() {
    let mut d = Driver::new();
    d.tap(Text::LengthLonger.name());
    d.tap(&Text::Bar.with(2));
    let pad = Text::Pad.with(20);
    let was = d.lit(19);
    d.tap(&pad);
    assert_ne!(d.lit(19), was);
    d.later(400.0);
    d.tap(Text::LengthShorter.name());
    assert_eq!((d.length(), d.bar()), (16, 0), "back on the first bar");
    assert_ne!(d.lit(19), was, "kept past the end");
    d.tap(Text::LengthLonger.name());
    d.tap(&Text::Bar.with(2));
    assert!(d.shows(&pad));
    assert_ne!(d.lit(19), was, "and back");
}

/// S1: the velocity keys stamp new steps, at full velocity accented or at
/// 90%, and each lets the other go.
#[test]
fn the_velocity_keys_stamp_new_steps() {
    let mut d = Driver::new();
    let dark = d.dark_row();
    d.tap(Text::FixedVelocity.name());
    d.tap_at(d.pad(dark));
    let step = d.step_at(dark).expect("lit");
    assert!((step.velocity - 0.9).abs() < 1e-9 && !step.accent);
    d.later(400.0);

    d.tap(Text::Accent.name());
    assert!(!d.on(Text::FixedVelocity.name()), "one at a time");
    d.tap_at(d.pad(dark + 1));
    let step = d.step_at(dark + 1).expect("lit");
    assert!((step.velocity - 1.0).abs() < 1e-9 && step.accent);
    d.later(400.0);

    d.tap(Text::Accent.name());
    d.tap_at(d.pad(dark + 2));
    let step = d.step_at(dark + 2).expect("lit");
    assert_eq!(step, d.plain(), "neither: the plain step");
}

/// S1: Chromatic turns a melodic track's pads into keys a semitone apart,
/// the root's keys marked; a drum track's pads stay steps.
#[test]
fn chromatic_makes_a_melodic_tracks_pads_keys() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    assert!(!d.enabled(Text::ChromaticPads.name()), "drums");
    d.focus_track("Bass");
    let pads = d.pads();
    d.tap(Text::ChromaticPads.name());
    assert_eq!(d.said(), Some(Text::KeysSaid.name().to_owned()));
    let keys = d.keys();
    assert_eq!(keys.len(), 16);
    // The lowest key bottom left, on the track's root: A1.
    assert_eq!(d.key_at(pads[12]), Text::PlayNote.with("A1"));
    assert_eq!(d.key_at(pads[13]), Text::PlayNote.with("A#1"));
    assert_eq!(d.key_at(pads[8]), Text::PlayNote.with("C#2"));
    let off = (d.nodes.iter().map(|(_, n)| n))
        .filter(|n| n.description() == Some(Text::OffScale.name()))
        .count();
    assert_eq!(off, 16 - 10, "ten keys of the minor scale's sixteen");
    assert_eq!(d.keys(), keys, "a frame on, still keys");

    d.focus_track("Kick");
    assert!(d.keys().is_empty(), "drums show steps");
    d.focus_track("Bass");
    assert_eq!(d.keys().len(), 16, "the mode stays");
    d.tap(Text::ChromaticPads.name());
    assert_eq!(d.said(), Some(Text::StepsSaid.name().to_owned()));
    assert!(d.keys().is_empty());
}

/// S1: in Chromatic the arrows move the keys an octave, two at most
/// either way, and say the lowest key.
#[test]
fn the_arrows_move_the_keys_an_octave() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    assert!(d.enabled(Text::OctaveUp.name()));
    d.tap(Text::OctaveUp.name());
    assert_eq!(d.said(), Some(Text::OctaveSaid.with("A2")));
    assert_eq!(d.key_at(low), Text::PlayNote.with("A2"));
    d.tap(Text::OctaveUp.name());
    assert!(!d.enabled(Text::OctaveUp.name()), "two up at most");
    for _ in 0..4 {
        d.tap(Text::OctaveDown.name());
    }
    assert!(!d.enabled(Text::OctaveDown.name()), "two down at most");
    assert_eq!(d.key_at(low), Text::PlayNote.with("A-1"));
    // The keyboard's own octave keys do the same.
    d.key("Equals", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.key_at(low), Text::PlayNote.with("A0"));
    d.key("Minus", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.key_at(low), Text::PlayNote.with("A-1"));
}

/// S1: a finger on a key sounds its note on the track's instrument and
/// lifting it lets go; Chords plays the scale's triad on it.
#[test]
fn a_key_plays_while_held_and_chords_play_three() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    d.sent();
    d.fingers(&[(5, Phase::Down, low)]);
    let on = d.sent();
    assert_eq!(on.len(), 1);
    let (slot, struck, pitch, velocity) = on[0];
    assert!(struck && (pitch + 2.25).abs() < 1e-6 && (velocity - 0.8).abs() < 1e-6);
    assert_eq!(d.said(), Some(Text::NoteSaid.with("A1")));
    d.idle(300.0);
    assert!(d.sent().is_empty(), "held");
    d.fingers(&[(5, Phase::Up, low)]);
    assert_eq!(d.sent(), vec![(slot, false, pitch, 0.0)]);
    assert!(!d.can_undo(), "playing is no edit");

    d.tap(Text::Chords.name());
    assert_eq!(d.said(), Some(Text::ChordsOn.name().to_owned()));
    assert_eq!(d.key_at(low), Text::PlayChord.with("A1"));
    d.sent();
    d.fingers(&[(6, Phase::Down, low)]);
    let chord: Vec<f32> = d.sent().iter().map(|n| n.2).collect();
    let semis: Vec<i32> = chord
        .iter()
        .map(|p| ((p + 2.25) * 12.0).round() as i32)
        .collect();
    assert_eq!(semis, vec![0, 3, 7], "the minor triad");
    d.fingers(&[(6, Phase::Cancel, low)]);
    assert_eq!(d.sent().len(), 3, "a cancel lets go");
}

/// S1: a held key plays on as it sounds: up and down bend it, left and
/// right play it softer and harder; no edit, and the pads stay keys.
#[test]
fn a_held_key_bends_up_and_down_and_swells_across() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    d.sent();
    d.fingers(&[(5, Phase::Down, low)]);
    let (slot, _, pitch, _) = d.sent()[0];
    d.fingers(&[(5, Phase::Move, low + vec2(0.0, -40.0))]);
    let shapes = std::mem::take(&mut d.shapes);
    let bend = shapes.iter().find(|s| s.1 == Expr::Pitch).expect("a bend");
    assert_eq!((bend.0, bend.2), (slot, pitch), "the note held");
    assert!(
        bend.3 > 0.0 && bend.3 <= 2.0 / 12.0,
        "up, a tone at most: {}",
        bend.3
    );
    d.fingers(&[(5, Phase::Move, low + vec2(-60.0, 40.0))]);
    let shapes = std::mem::take(&mut d.shapes);
    let value = |e| shapes.iter().find(|s| s.1 == e).expect("sent").3;
    assert!(value(Expr::Pitch) < 0.0, "down");
    assert!(value(Expr::Gain) < 1.0, "softer");
    d.fingers(&[(5, Phase::Up, low)]);
    assert_eq!(d.sent(), vec![(slot, false, pitch, 0.0)]);
    assert!(!d.can_undo(), "playing is no edit");
    assert_eq!(d.keys().len(), 16);
}

/// S1: under Hold, lifted keys keep sounding until Hold goes off or
/// another track is focused; a key from the keyboard plays a tap's length.
#[test]
fn hold_latches_keys_until_it_goes_off() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    d.tap(Text::HoldNotes.name());
    assert!(d.on(Text::HoldNotes.name()));
    d.sent();
    d.fingers(&[(5, Phase::Down, low)]);
    d.fingers(&[(5, Phase::Up, low)]);
    assert_eq!(d.sent().len(), 1, "latched");
    d.tap(Text::HoldNotes.name());
    let off = d.sent();
    assert!(off.len() == 1 && !off[0].1, "let go with Hold");

    d.tap(Text::HoldNotes.name());
    d.fingers(&[(5, Phase::Down, low)]);
    d.fingers(&[(5, Phase::Up, low)]);
    d.sent();
    d.focus_track("Lead");
    assert!(!d.on(Text::HoldNotes.name()), "another track");
    assert_eq!(d.sent().iter().filter(|n| !n.1).count(), 1);

    d.focus_track("Bass");
    d.assist(&Text::PlayNote.with("A1"), Action::Click, None);
    assert_eq!(d.sent().iter().filter(|n| n.1).count(), 1);
    d.idle(400.0);
    assert_eq!(
        d.sent().iter().filter(|n| !n.1).count(),
        1,
        "a tap's length"
    );
}

#[test]
fn the_keyboard_mutes_and_solos_the_focused_track_at_once() {
    let mut d = Driver::new();
    let (first, second) = {
        let tracks = d.app.session().project().tracks();
        (tracks[0].name.clone(), tracks[1].name.clone())
    };
    d.key("KeyM", Modifiers::SHIFT);
    assert_eq!((d.silent(0), d.silent(1)), (true, false));
    assert_eq!(d.said(), Some(Text::MuteSaid.with(&first)));
    d.key("Digit2", Modifiers::NONE);
    d.key("KeyS", Modifiers::SHIFT);
    assert_eq!(d.said(), Some(Text::SoloSaid.with(&second)));
    assert_eq!((d.silent(0), d.silent(1), d.silent(2)), (true, false, true));
    d.key("KeyS", Modifiers::SHIFT);
    assert_eq!(d.said(), Some(Text::OnSaid.with(&second)));
    assert!(!d.silent(0), "a solo cleared the mute");
    assert!(!d.silent(2), "and every track plays again");

    // The engine plays on: a mute waits for no bar.
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.key("KeyM", Modifiers::SHIFT);
    assert!(d.silent(1));
    // A new engine starts as the player left the old one.
    let patch = Patch::from_json(&d.app.patch().unwrap(), &confu_modules::MODULES).unwrap();
    d.engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert!(d.silent(1) && !d.silent(0));
}

/// The names of the tracks, in order.
fn names(d: &Driver) -> Vec<String> {
    let tracks = d.app.session().project().tracks();
    tracks.iter().map(|t| t.name.clone()).collect()
}

/// D1, D2: a track key selects its track; a double tap mutes it at the
/// next bar while the song plays, and at once with Shift.
#[test]
fn a_track_key_selects_and_a_double_tap_mutes_at_the_next_bar() {
    let mut d = Driver::new();
    let names = names(&d);
    let seq = d.app.session().project().tracks()[1].seq;
    d.tap(&names[1]);
    assert_eq!(d.app.session().selection().track(), Some(seq));
    assert_eq!(d.node(&names[1]).toggled(), Some(Toggled::True));
    assert!(!d.app.session().mutes().muted(seq), "one tap only selects");

    d.later(400.0);
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.tap(&names[1]);
    d.tap(&names[1]);
    assert!(d.app.session().mutes().muted(seq));
    assert_eq!(d.said(), Some(Text::MuteSaid.with(&names[1])));
    assert!(!d.silent(1), "it waits for the bar");
    let bar = 4.0 * 60.0 / d.engine.tempo() * 48_000.0;
    d.hear(bar as usize);
    assert!(d.silent(1), "and lands on it");
    assert!(!d.silent(0));

    // With Shift, at once.
    d.later(400.0);
    d.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
    d.tap(&names[1]);
    d.tap(&names[1]);
    d.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert!(!d.silent(1));
    assert!(!d.can_undo(), "mutes are the performance's, not edits");
}

/// B6: a keyboard plays the selected track: the engine is told each
/// selection, and a new engine is told it again.
#[test]
fn a_keyboard_plays_the_selected_track() {
    let mut d = Driver::new();
    let names = names(&d);
    let seq = d.app.session().project().tracks()[1].seq;
    assert_eq!(d.selected.len(), 1, "the first engine is told at once");
    d.tap(&names[1]);
    assert_eq!(d.selected.last(), Some(&Some(seq)));
    let told = d.selected.len();
    d.frame(Vec::new());
    assert_eq!(d.selected.len(), told, "only a change is sent");

    let patch = Patch::from_json(&d.app.patch().unwrap(), &confu_modules::MODULES).unwrap();
    d.engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert_eq!(d.hear(4_800), 0.0, "a new engine starts silent");
    d.engine.receive_midi(0, 0, &[0x90, 60, 127]);
    assert!(d.hear(4_800) > 0.01, "a key on any channel plays the track");
    assert_eq!(d.selected.last(), Some(&Some(seq)));
}

/// D2: a finger resting on a track key lifts it; where it lets go the
/// track goes, in one undo step. One that slides first moves nothing.
#[test]
fn holding_a_track_key_drags_the_track_in_one_undo_step() {
    let mut d = Driver::new();
    let before = names(&d);
    let from = d.centre(&before[1]);
    let pitch = d.centre(&before[2]).x - from.x;

    // Slid at once: a scroll, nothing more.
    d.fingers(&[(10, Phase::Down, from)]);
    d.fingers(&[(10, Phase::Move, from + vec2(2.0 * pitch, 0.0))]);
    d.idle(500.0);
    d.fingers(&[(10, Phase::Up, from + vec2(2.0 * pitch, 0.0))]);
    assert_eq!(names(&d), before);
    assert!(d.app.session().selection().track() != Some(d.app.session().project().tracks()[1].seq));

    d.fingers(&[(11, Phase::Down, from)]);
    d.idle(450.0);
    for k in 1..=8 {
        let to = from + vec2(2.2 * pitch * k as f32 / 8.0, 0.0);
        d.fingers(&[(11, Phase::Move, to)]);
    }
    d.fingers(&[(11, Phase::Up, from + vec2(2.2 * pitch, 0.0))]);
    let mut moved = before.clone();
    let lifted = moved.remove(1);
    moved.insert(3, lifted);
    assert_eq!(names(&d), moved);
    d.tap("Undo");
    assert_eq!(names(&d), before, "one step");
}

/// The track keys for keys and assistive tools: Tab reaches them, the
/// arrows walk the tracks, Alt and the arrows move one, a click selects.
#[test]
fn the_track_keys_answer_keys_and_assistive_tools() {
    let mut d = Driver::new();
    let before = names(&d);
    let seq = |d: &Driver, n: usize| d.app.session().project().tracks()[n].seq;
    d.assist(&before[2], Action::Click, None);
    assert_eq!(d.app.session().selection().track(), Some(seq(&d, 2)));

    d.focus_on(&before[0]);
    d.key("ArrowRight", Modifiers::NONE);
    assert_eq!(d.app.session().selection().track(), Some(seq(&d, 1)));
    d.frame(Vec::new());
    let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
    assert_eq!(
        focused.and_then(|(_, n)| d.name(n)),
        Some(before[1].clone())
    );

    // Alt and the arrows move the focused key's track, and the focus
    // goes with it.
    d.key("ArrowRight", Modifiers::ALT);
    let mut moved = before.clone();
    moved.swap(1, 2);
    assert_eq!(names(&d), moved);
    d.frame(Vec::new());
    let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
    assert_eq!(
        focused.and_then(|(_, n)| d.name(n)),
        Some(before[1].clone())
    );
    assert!(!d.playing(), "Space and Enter stay the key's");
    d.key("Enter", Modifiers::NONE);
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing());
}

/// The first pad of each beat says so. While the music plays, only the
/// dot display moves of itself; with motion reduced, not even that: the
/// tempo holds still, no ring of light sets out, and the gear jumps.
#[test]
fn beats_stand_out_and_only_the_dot_display_moves() {
    let mut d = Driver::new();
    let beat = |d: &Driver, n: usize| {
        let said = d.node(&Text::Pad.with(n)).description()?.to_owned();
        let beat = Text::PadBeat.with("");
        (said.split(", ")).find_map(|s| s.strip_prefix(&beat).map(str::to_owned))
    };
    let beats: Vec<(usize, String)> = (1..=16)
        .filter_map(|n| beat(&d, n).map(|b| (n, b)))
        .collect();
    let bar = [(1, "1.1"), (5, "1.2"), (9, "1.3"), (13, "1.4")].map(|(n, b)| (n, b.to_owned()));
    assert_eq!(beats, bar);
    let session = d.app.session();
    let tempo = (session.project().song(session.cue().song))
        .expect("a song")
        .tempo;
    let play = Text::PlayAt.with(tempo.round());
    // Frames that ask for the next at once, from the pointer coming over
    // the gear until a third of a second on.
    let gear = d.centre(Text::ShowSettings.name());
    let sliding = |d: &mut Driver| {
        d.moved(gear);
        let mut busy = usize::from(d.again == Some(0.0));
        for _ in 0..20 {
            d.frame(Vec::new());
            busy += usize::from(d.again == Some(0.0));
        }
        d.moved(pos2(1.0, 1.0));
        d.idle(500.0);
        busy
    };
    let column = 1000.0 / speaker::SPEED;
    d.hear(0);
    d.tap(Text::Play.name());
    assert_eq!(d.said(), Some(play.clone()));
    assert!(d.again.is_some_and(|ms| ms <= column), "a column at a time");
    d.hear(d.sixteenth() / 2);
    assert_eq!(d.app.pulses(), 1, "the downbeat's kick rings");
    d.later(6000.0);
    // A frame for the engine's figure going stale, then rest.
    assert_eq!(d.said(), Some(String::new()), "gone by");
    assert!(
        d.again.is_some_and(|ms| ms > 10_000.0),
        "and the frames rest till the Band"
    );
    let frames = (0.16 * 60.0) as usize;
    assert!(sliding(&mut d) >= frames, "the gear slides out");
    // With motion reduced.
    d.app.motion(true, d.time * 1000.0);
    d.app.transport(Input::Stop);
    d.frame(Vec::new());
    d.tap(Text::Play.name());
    assert_eq!(d.said(), Some(play.clone()));
    // A frame for Play turning Pause, then nothing until the hold ends.
    d.frame(Vec::new());
    let held = speaker::MESSAGE_HOLD_MS - 100.0;
    assert!(
        d.again.is_some_and(|ms| ms > held),
        "held still: {:?}",
        d.again
    );
    let pulses = d.app.pulses();
    for _ in 0..4 {
        d.hear(d.sixteenth() * 4);
    }
    assert_eq!(d.app.pulses(), pulses, "no ring for a bar of kicks");
    assert_eq!(d.status(), Some(play), "still reads out");
    d.later(speaker::MESSAGE_HOLD_MS);
    assert_eq!(d.said(), Some(String::new()));
    assert!(
        d.again.is_some_and(|ms| ms > 10_000.0),
        "rests till the Band"
    );
    // The frames the pointer's coming over takes, without a slide.
    assert!(sliding(&mut d) <= 2, "the gear jumps out");
}

#[test]
fn the_instrument_key_is_icon_only_and_the_fx_key_matches_the_tabs_on_every_layout() {
    for window in [vec2(390.0, 640.0), vec2(1440.0, 900.0)] {
        let d = Driver::sized(window);
        let sound = d.node(Text::InstrumentKey.name());
        assert_eq!(sound.role(), Role::Button);
        assert_eq!(sound.value(), None, "an icon, no words");
        let fx = d.node(Text::Fx.name());
        assert_eq!(fx.role(), Role::Button);
        let fx = fx.bounds().expect("bounds");
        let mixer = d.node(Text::ShowMixer.name()).bounds().expect("bounds");
        assert!(
            (fx.height() - mixer.height()).abs() < 1.0,
            "{fx:?} {mixer:?}"
        );
        assert!(fx.y0 > mixer.y1, "the last of the side keys");
        // It ends with the middle: beside the pads, over the tracks.
        let pads = d.pads().into_iter().map(|p| p / d.scale());
        let (right, low) = pads.fold((0.0, 0.0), |(x, y), p| (p.x.max(x), p.y.max(y)));
        assert!(fx.x0 > f64::from(right) && fx.y1 > f64::from(low), "{fx:?}");
        let track = d.node(&d.app.session().project().tracks()[0].name);
        assert!(fx.y1 < track.bounds().expect("bounds").y0, "{fx:?}");
    }
}

/// Play, Stop and Record set their glyphs as tall as the instrument key's
/// on every layout, as the first version's image boxes were, and arming
/// turns Record's glyph red at full strength; disarming takes it back.
#[test]
fn the_transport_glyphs_match_the_instrument_key_and_record_turns_red() {
    let icons = Icons::built_in().expect("icons");
    for window in [vec2(390.0, 640.0), vec2(1440.0, 900.0)] {
        let mut d = Driver::sized(window);
        // The box each glyph is set in, in pixels, from the part of it
        // the art inks.
        let set = |d: &Driver, text: Text, icon: &Icon| {
            let (drawn, _) = d.ink(text.name());
            drawn.height() * icon.view.height() / icon.inked().height() * d.scale()
        };
        let keyboard = set(&d, Text::InstrumentKey, &icons.keys);
        assert!(keyboard > 8.0, "{keyboard}");
        for (text, icon) in [
            (Text::Play, &icons.play),
            (Text::Stop, &icons.stop),
            (Text::Record, &icons.record),
        ] {
            let glyph = set(&d, text, icon);
            assert!(
                (glyph - keyboard).abs() < 2.0,
                "{}: {glyph} against {keyboard}",
                text.name()
            );
        }
        let red = |c: Color32| u16::from(c.r()) > 2 * u16::from(c.g().max(c.b()).max(24));
        let glyph = |d: &Driver| {
            let (drawn, colours) = d.ink(Text::Record.name());
            let ink = *colours.last().expect("a glyph");
            (drawn, ink)
        };
        let record = Text::Record.name();
        assert!(!red(glyph(&d).1), "red before it is armed");
        let idle = glyph(&d).0;
        d.tap(record);
        d.frame(Vec::new());
        let (drawn, ink) = glyph(&d);
        assert!(red(ink) && ink.a() == 255, "{ink:?}");
        assert!(
            (drawn.height() - idle.height()).abs() < 0.5,
            "{drawn:?} {idle:?}"
        );
        d.tap(record);
        d.frame(Vec::new());
        assert!(!red(glyph(&d).1), "red once disarmed");
    }
}

#[test]
fn the_side_tabs_bring_up_their_views() {
    let mut d = Driver::new();
    let mixer = Text::ShowMixer.name();
    assert!(!d.on(mixer) && d.on(Text::ShowSequencer.name()));
    d.tap(mixer);
    assert!(d.on(mixer) && d.shows(&d.level(0)));
    d.tap(Text::ShowSequencer.name());
    assert!(!d.on(mixer) && !d.shows(&d.level(0)));
}

/// D4 on a wide window: the instrument key and the FX key open their side
/// panels, both at once, out beside a device that never moves. The key
/// shuts its panel again, or the panel's X, which hands the focus back to
/// the key; Escape shuts both, and none of it is an undo step.
#[test]
fn portrait_drawers_open_at_native_size_without_moving_the_device() {
    let window = vec2(390.0, 640.0);
    let mut d = Driver::sized(window);
    let (instrument, rack) = (Text::InstrumentPanel.name(), Text::EffectsRack.name());
    let (sound, fx) = (Text::InstrumentKey.name(), Text::Fx.name());
    let device = |d: &Driver| [d.centre(Text::Play.name()), d.centre(fx)];
    let still = device(&d);
    // In pixels, as the page measures.
    let bounds = |d: &Driver, name| {
        let b = d.node(name).bounds().expect("bounds");
        let k = f64::from(d.scale());
        (b.x0 * k, b.x1 * k)
    };

    d.tap(sound);
    d.frame(Vec::new());
    let drawer = Text::InstrumentDrawer.name();
    assert_eq!(d.node(drawer).role(), Role::Dialog);
    let (left, right) = bounds(&d, instrument);
    assert!(left.abs() < 0.5, "from the window's left: {left}");
    assert!(
        right - left > 300.0,
        "at the window's own size: {}",
        right - left
    );
    // The drawer holds the fingers under it: a pad there stays dark.
    let under = d.pads().into_iter().find(|p| f64::from(p.x) < right - 8.0);
    d.tap_at(under.expect("a pad under the drawer"));
    d.frame(Vec::new());
    assert!(!d.can_undo() && d.shows(drawer), "the device is held still");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(drawer) && !d.shows(instrument), "Escape shuts it");
    assert_eq!(d.focused().as_deref(), Some(sound), "the focus goes back");

    d.tap(fx);
    d.frame(Vec::new());
    assert_eq!(d.node(Text::EffectsDrawer.name()).role(), Role::Dialog);
    let (_, right) = bounds(&d, rack);
    let (key, _) = bounds(&d, fx);
    assert!(
        right <= key + 0.5,
        "short of the side keys: {right} > {key}"
    );
    d.key("KeyI", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(
        d.shows(instrument) && !d.shows(rack),
        "one drawer at a time"
    );
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(rack) && !d.shows(instrument));
    // The veil over the rest shuts the drawer: above the side keys.
    d.tap_at(pos2(window.x - 6.0, 6.0));
    d.frame(Vec::new());
    assert!(!d.shows(rack) && !d.on(fx), "a tap on the veil shuts it");
    assert_eq!(d.focused().as_deref(), Some(fx));
    assert!(!d.can_undo(), "no undo step");
    assert_eq!(device(&d), still, "the device never moves");
}

#[test]
fn phone_gear_tabs_stay_in_reach_beside_an_open_drawer() {
    let mut d = Driver::sized(vec2(412.0, 915.0));
    let (drawer, mixer) = (Text::InstrumentDrawer.name(), Text::ShowMixer.name());
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    assert!(d.shows(drawer) && !d.on(mixer));
    d.tap(mixer);
    d.frame(Vec::new());
    assert!(d.on(mixer), "the tab answers above the veil");
    assert!(!d.shows(drawer), "and the drawer shuts");
    assert!(!d.can_undo(), "no undo step");
}

#[test]
fn side_panels_open_on_their_keys_and_close_on_the_key_or_their_x() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let (instrument, rack) = (Text::InstrumentPanel.name(), Text::EffectsRack.name());
    let (sound, fx) = (Text::InstrumentKey.name(), Text::Fx.name());
    let device = |d: &Driver| [d.centre(Text::Play.name()), d.centre(fx)];
    let still = device(&d);
    assert!(!d.shows(instrument) && !d.shows(rack), "shut at start");
    assert!(!d.on(sound) && !d.on(fx));

    d.tap(sound);
    d.tap(fx);
    d.frame(Vec::new());
    assert!(d.on(sound) && d.on(fx), "both keys read pressed");
    for name in [instrument, rack] {
        assert_eq!(d.node(name).role(), Role::Region, "{name}");
    }
    assert_eq!(device(&d), still, "the device never moves");
    let bounds = |d: &Driver, name| d.node(name).bounds().expect("bounds");
    let (left, right) = (bounds(&d, instrument), bounds(&d, rack));
    let play = d.node(Text::Play.name()).bounds().expect("bounds");
    let key = bounds(&d, fx);
    assert!(left.x1 < play.x0, "the instrument at the left: {left:?}");
    assert!(right.x0 > key.x1, "the rack past the side keys: {right:?}");
    let project = d.app.session().project();
    let track = &project.tracks()[0];
    let voice = project.topology().voice(track.target).expect("a voice");
    let machine = descriptor(voice.instrument.module)
        .expect("registered")
        .name;
    assert!(d.shows(machine), "the panel names the track's machine");
    for pedal in &voice.effects {
        let name = descriptor(pedal.module).expect("registered").name;
        assert!(d.shows(name), "the rack lists {name}");
    }

    d.tap(sound);
    d.frame(Vec::new());
    assert!(
        !d.shows(instrument) && d.shows(rack),
        "the key shuts its own"
    );
    assert!(!d.on(sound) && d.on(fx));

    d.tap(Text::CloseEffects.name());
    d.frame(Vec::new());
    assert!(!d.shows(rack) && !d.on(fx), "the X shuts the rack");
    assert_eq!(
        d.focused().as_deref(),
        Some(fx),
        "the focus goes back to FX"
    );

    d.key("KeyI", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(instrument), "I opens the instrument");
    d.tap(Text::ClosePanel.name());
    d.frame(Vec::new());
    assert!(!d.shows(instrument), "Close panel shuts it");
    assert_eq!(d.focused().as_deref(), Some(sound));

    d.key("KeyI", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(instrument) && d.shows(rack), "I and T open both");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(instrument) && !d.shows(rack), "Escape shuts both");
    assert!(!d.can_undo(), "opening and shutting is no undo step");
    assert_eq!(device(&d), still);

    // Zoomed in, the panel lies over the device and takes the fingers
    // under it: a tap there lights no pad.
    d.key("KeyI", Modifiers::NONE);
    let under = (0..6).find_map(|_| {
        d.key("Equal", Modifiers::COMMAND);
        d.frame(Vec::new());
        let b = bounds(&d, instrument);
        let inside = |p: &Pos2| {
            let p = *p / d.scale();
            (b.x0..b.x1).contains(&f64::from(p.x)) && (b.y0..b.y1).contains(&f64::from(p.y))
        };
        d.pads().into_iter().find(inside)
    });
    d.tap_at(under.expect("a pad under the panel"));
    d.frame(Vec::new());
    assert!(!d.can_undo(), "the pad under the panel stays dark");
    assert!(d.shows(instrument));
}

/// The stopped screen's slider wheel: four sliders of the selected track,
/// slid from where they stand, never jumping to the touch; a sideways
/// drag, a tab, an arrow or a sideways wheel turns the bank and leaves the
/// sound alone; the wheel steps a slider; only real edits are undo steps.
#[test]
fn stopped_screen_sliders_slide_swipe_and_turn_banks() {
    let mut d = Driver::new();
    let tune = |d: &Driver| d.node("Kick Tune").numeric_value().expect("a value");
    let bank = Driver::bank;
    assert_eq!(bank(&d), "Perform");
    let before = tune(&d);
    assert!(
        d.node("Kick Tune")
            .value()
            .is_some_and(|v| v.ends_with(" Hz"))
    );

    let at = d.centre("Kick Tune");
    d.tap_at(at + vec2(0.0, -30.0));
    assert_eq!(tune(&d), before, "a touch does not jump the value");
    d.drag_by("Kick Tune", vec2(0.0, -60.0));
    let up = tune(&d);
    assert!(up > before, "{before} → {up}");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(tune(&d), before);
    assert!(!d.can_undo());

    d.drag_by("Kick Tune", vec2(-8.0, 0.0));
    assert_eq!(bank(&d), "Perform", "a short swipe springs back");
    d.drag_by("Kick Tune", vec2(-80.0, 2.0));
    assert_eq!(bank(&d), "Voice", "left turns to the next bank");
    assert_eq!(tune(&d), before, "the sound stays");
    assert!(!d.can_undo(), "a swipe is no step");
    d.drag_by("Kick Tune", vec2(80.0, -2.0));
    assert_eq!(bank(&d), "Perform", "right turns back");

    d.tap("Next bank");
    assert_eq!(bank(&d), "Voice");
    d.tap("Perform bank");
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Perform");
    d.tap("Previous bank");
    assert_ne!(bank(&d), "Perform", "the wheel wraps");
    let last = bank(&d);
    let arrow = d.centre("Next bank");
    d.down(arrow);
    d.idle(700.0);
    d.up(arrow);
    assert_eq!(bank(&d), "Level", "a held arrow turns on from {last}");
    assert!(
        d.nodes
            .iter()
            .all(|(_, n)| d.name(n).as_deref() != Some("Perform bank"))
    );

    d.tap("Voice bank");
    d.frame(Vec::new());
    d.tap("Perform bank");
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Perform");
    let at = d.centre("Kick Tune");
    d.wheel(at, vec2(-60.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Voice", "a sideways wheel turns the bank");
    d.wheel(at, vec2(30.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Voice", "half a turn waits");
    d.wheel(at, vec2(30.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Perform");
    assert!(!d.can_undo());
    d.wheel(at, vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert!(tune(&d) > before, "the wheel steps a slider up");
    assert!(d.can_undo());

    let tempo = |d: &Driver| d.app.session().project().songs()[0].tempo;
    let bpm = tempo(&d);
    let at = d.centre("Tempo");
    d.wheel(at, vec2(0.0, 80.0));
    assert_eq!(tempo(&d), bpm.round() + 2.0, "a notch a beat a minute");
    d.wheel(at, vec2(0.0, -40.0));
    assert_eq!(tempo(&d), bpm.round() + 1.0);
}

/// A drag along the bank rail turns it while the finger goes, one bank
/// each most of a bank's width, and edits no sound; the tab let go on is
/// not picked.
#[test]
fn a_drag_on_the_bank_rail_turns_it_as_it_goes() {
    let mut d = Driver::new();
    let selected = |d: &Driver| {
        let tab = (d.nodes.iter().map(|(_, n)| n))
            .find(|n| n.role() == Role::Tab && n.is_selected() == Some(true));
        d.name(tab.expect("a bank showing")).expect("a name")
    };
    let tune = |d: &Driver| d.node("Kick Tune").numeric_value();
    let (name, before) = (selected(&d), tune(&d));
    assert_eq!(name, "Perform bank");
    let b = d.node(&name).bounds().expect("bounds");
    let width = b.width() as f32 * d.scale();
    let at = d.centre(&name);
    d.down(at);
    for k in 1..=4 {
        d.moved(at - vec2(width * 0.83 * k as f32 / 4.0, 0.0));
    }
    d.frame(Vec::new());
    assert_eq!(
        selected(&d),
        "Voice bank",
        "it turns before the finger lifts"
    );
    d.up(at - vec2(width * 0.83, 0.0));
    d.frame(Vec::new());
    assert_eq!(selected(&d), "Voice bank", "the release picks no tab");
    d.tap(&name);
    d.frame(Vec::new());
    assert_eq!(selected(&d), name);
    assert_eq!(tune(&d), before, "the sound stays");
    assert!(!d.can_undo());

    d.drag_by(&name, vec2(-width * 2.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(selected(&d), "EQ gain bank", "two widths, three banks");
}

/// Legacy e2e: holding a step turns sound edits into that step's locks.
/// The instrument's sliders lock the held step and say so; the track's
/// own sound stays; Escape lets go; Delete takes the lock away; undo
/// brings it back, and a drag is one step.
#[test]
fn holding_a_step_turns_sound_edits_into_its_locks() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let cutoff = |d: &Driver| {
        let p = d.app.session().project();
        let bass = &p.tracks()[d.track("Bass")];
        p.param(bass.target, "cutoff")
    };
    let lock = |d: &Driver| {
        let step = d.step_at(0).expect("step 1 plays");
        step.locks
            .iter()
            .find(|(k, _)| k == "cutoff")
            .map(|&(_, v)| v)
    };
    let own = cutoff(&d);
    let base = d.node("Cutoff").value().map(str::to_owned);
    let hold = |d: &mut Driver| {
        let at = d.pad(0);
        d.fingers(&[(1, Phase::Down, at)]);
        d.idle(400.0);
        d.fingers(&[(1, Phase::Up, at)]);
        d.frame(Vec::new());
        assert_eq!(d.bank(), "Step", "a step held shows its own values");
        d.tap("Note & condition bank");
        d.frame(Vec::new());
        d.tap("Perform bank");
        d.frame(Vec::new());
    };
    hold(&mut d);
    assert_eq!(d.picks(), [0]);
    let name = "Cutoff, step lock";
    assert!(d.node(name).description().is_none(), "no lock yet");
    d.focus_on(name);
    d.key("End", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(lock(&d), Some(20_000.0));
    assert_eq!(d.node(name).value(), Some("20.0 kHz"));
    assert_eq!(d.node(name).description(), Some(Text::StepLocked.name()));
    assert_eq!(cutoff(&d), own, "the track's own cutoff stays");

    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.picks().is_empty(), "Escape lets go");
    assert_eq!(d.node("Cutoff").value().map(str::to_owned), base);

    hold(&mut d);
    d.focus_on(name);
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(lock(&d), None, "Delete takes the lock away");
    assert!(d.step_at(0).is_some(), "and leaves the step");
    assert_eq!(d.picks(), [0]);
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(lock(&d), Some(20_000.0), "undo brings it back");

    d.drag_by(name, vec2(0.0, 60.0));
    let dragged = lock(&d).expect("a lock");
    assert!(dragged < 20_000.0, "{dragged}");
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(lock(&d), Some(20_000.0), "a drag is one step");
    assert_eq!(cutoff(&d), own);
}

/// A held step's own values come first on the slider wheel, as the first
/// version laid them: its velocity, timing, chance and ratchet, then its
/// note, length and condition. Each key turns one stop and edits that
/// step alone; Escape lets go and the banks go with it.
#[test]
fn a_held_step_shows_its_own_values_first() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let step = |d: &Driver| d.step_at(0).expect("step 1 plays").clone();
    let at = d.pad(0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Step");
    let ratchet = "Held step ratchet";
    d.focus_on(ratchet);
    for (hits, said) in [(2, "2X"), (3, "3X")] {
        d.key("ArrowUp", Modifiers::NONE);
        d.frame(Vec::new());
        assert_eq!(step(&d).ratchet, hits);
        assert_eq!(d.node(ratchet).value(), Some(said));
    }
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(step(&d).ratchet, 2, "each press is a step of undo");

    d.tap("Note & condition bank");
    d.frame(Vec::new());
    let condition = "Held step condition";
    d.focus_on(condition);
    for (code, said) in [(3, "1st"), (4, "!1st"), (1, "Fill"), (2, "!Fill")] {
        d.key("ArrowUp", Modifiers::NONE);
        d.frame(Vec::new());
        assert_eq!(step(&d).condition, code);
        assert_eq!(d.node(condition).value(), Some(said));
    }
    let length = "Held note length";
    assert!(
        d.node(length)
            .value()
            .is_some_and(|v| v.starts_with("Trk "))
    );
    d.focus_on(length);
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(step(&d).length, Some(0.25));
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(step(&d).length, None, "Delete plays the track's gate again");
    assert!(d.step_at(0).is_some(), "and leaves the step");

    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Perform", "Escape lets go of the step's banks");
    assert!(!d.shows("Step bank"));

    // A drum step takes a pitch in place of the note, and no length.
    d.focus_track("Kick");
    let at = d.pad(0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    d.tap("Note & condition bank");
    d.frame(Vec::new());
    let pitch = "Held step pitch";
    d.focus_on(pitch);
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.node(pitch).value(), Some("+1"));
    assert!(!d.shows("Held note length"));
}

/// The track's colour key, as the first version had it: a window of the
/// palette, Auto and an RGB entry. A choice is one undo step and saves
/// with the song; a bad hex reads invalid; Escape shuts the window and
/// nothing else.
#[test]
fn the_colour_key_picks_a_palette_colour_or_rgb() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let bass = d.track("Bass");
    let colour = |d: &Driver| d.app.session().project().tracks()[bass].colour.clone();
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    let auto = Text::TrackColourOf.with("Auto");
    assert!(d.shows(&auto), "the key reads Auto");
    assert!(!d.shows(Text::TrackColour.name()), "its window shut");

    d.tap(&auto);
    d.frame(Vec::new());
    assert_eq!(d.node(Text::TrackColour.name()).role(), Role::Dialog);
    assert_eq!(d.node(Text::Palette.name()).role(), Role::RadioGroup);
    assert!(d.on("Auto"), "Auto chosen");
    d.tap("Ember");
    d.frame(Vec::new());
    assert!(!d.shows(Text::TrackColour.name()), "a choice shuts it");
    assert_eq!(colour(&d).as_deref(), Some("ember"));
    assert!(d.shows(&Text::TrackColourOf.with("Ember")));
    assert_eq!(d.focused(), Some(Text::TrackColourOf.with("Ember")));

    d.tap(&Text::TrackColourOf.with("Ember"));
    d.tap("RGB");
    d.frame(Vec::new());
    let hex = Text::HexColour.name();
    assert_eq!(
        d.focused().as_deref(),
        Some(hex),
        "the entry takes the keys"
    );
    d.type_text("#zz0");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.node(hex).invalid(), Some(Invalid::True), "a bad hex");
    assert_eq!(colour(&d).as_deref(), Some("ember"), "and no change");
    for _ in 0..4 {
        d.key("Backspace", Modifiers::NONE);
    }
    d.type_text("3C9");
    d.frame(Vec::new());
    assert_eq!(d.node(hex).invalid(), None, "typing clears the mark");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(
        colour(&d).as_deref(),
        Some("#33cc99"),
        "three digits expand"
    );
    assert!(d.shows(&Text::TrackColourOf.with("#33cc99")));
    assert!(d.sent().is_empty(), "the letters played no notes");

    // It saves with the song.
    let saved = d.app.session().project().to_json();
    let project = Project::from_json(&saved).expect("a project");
    let mut again = Driver::with(project, vec2(1440.0, 900.0));
    again.focus_track("Bass");
    again.tap(Text::InstrumentKey.name());
    again.frame(Vec::new());
    assert!(again.shows(&Text::TrackColourOf.with("#33cc99")));

    // Escape shuts the window, not the panel, with no change.
    let key = Text::TrackColourOf.with("#33cc99");
    d.tap(&key);
    d.frame(Vec::new());
    assert!(d.shows(Text::TrackColour.name()));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(
        !d.shows(Text::TrackColour.name()),
        "Escape shuts the window"
    );
    assert!(d.shows(Text::InstrumentPanel.name()), "and not the panel");
    assert_eq!(d.focused(), Some(key.clone()), "the focus back on the key");
    assert_eq!(colour(&d).as_deref(), Some("#33cc99"));

    d.tap(&key);
    d.tap("Auto");
    d.frame(Vec::new());
    assert_eq!(colour(&d), None, "Auto gives the role's colour back");
    assert!(d.shows(&auto));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(colour(&d).as_deref(), Some("#33cc99"), "one undo step");
}

/// A real song edited through the designed controls and saved: a step
/// placed accented and given a ratchet while held, the tempo a beat up,
/// all kept through a save and a reload; then the bass's filter bank,
/// the stage look and the mixer, with no edit lost.
#[test]
fn edits_and_saves_a_real_song_through_the_designed_controls() {
    let window = vec2(1440.0, 900.0);
    let mut d = Driver::sized(window);
    assert!(d.step_at(2).is_none(), "step 3 starts off");
    d.tap(Text::Accent.name());
    assert!(d.on(Text::Accent.name()), "ACCENT stamps new steps");
    d.tap_at(d.pad(2));
    d.frame(Vec::new());
    let step = d.step_at(2).expect("step 3 plays").clone();
    assert!(step.accent, "placed accented");

    let at = d.pad(2);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Step", "a held step shows its own values");
    d.focus_on("Held step ratchet");
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.step_at(2).map(|s| s.ratchet), Some(2));
    d.key("Escape", Modifiers::NONE);

    let tempo = |d: &Driver| {
        let project = d.app.session().project();
        project.song(d.app.session().cue().song).map(|s| s.tempo)
    };
    let was = tempo(&d).expect("a tempo");
    d.focus_on(Text::Tempo.name());
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    let now = tempo(&d).expect("a tempo");
    assert!(now > was, "the tempo goes up: {was} → {now}");

    // Saved and opened again, every edit is there.
    let saved = d.app.session().project().to_json();
    let mut d = Driver::with(Project::from_json(&saved).expect("a project"), window);
    let step = d.step_at(2).expect("step 3 kept").clone();
    assert!(step.accent && step.ratchet == 2, "the step kept: {step:?}");
    assert_eq!(tempo(&d), Some(now), "the tempo kept");

    d.focus_track("Bass");
    for _ in 0..8 {
        if d.bank() == "Filter" {
            break;
        }
        d.tap("Next bank");
        d.frame(Vec::new());
    }
    assert_eq!(d.bank(), "Filter");
    assert!(d.shows("Cutoff"), "the filter bank shows the cutoff");

    d.tap(Text::Studio.name());
    assert_eq!(d.app.tokens().theme, STAGE);
    d.key("KeyW", Modifiers::NONE);
    d.frame(Vec::new());
    let name = d.app.session().project().tracks()[0].name.clone();
    assert!(d.shows(&format!("{name} mute")), "the mixer shows");
    assert_eq!(d.app.session().project().to_json(), saved, "no edit lost");
}

/// The track's actions in the instrument panel: its name typed and
/// kept, Delete track asked twice, and undo giving back the exact lane,
/// its place, steps and voice; the name saves with the song.
#[test]
fn track_edits_persist_and_undo_restores_the_exact_lane() {
    let window = vec2(1440.0, 900.0);
    let mut d = Driver::sized(window);
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    let field = Text::TrackName.name();
    assert_eq!(d.node(field).value(), Some("Bass"));
    d.tap(field);
    d.frame(Vec::new());
    assert_eq!(d.focused().as_deref(), Some(field));
    d.key("KeyA", Modifiers::COMMAND);
    d.type_text("Pluck");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    let bass = d.track("Pluck");
    assert!(d.on("Pluck"), "renamed, still selected");
    assert!(d.sent().is_empty(), "the letters played no notes");

    // Escape takes a delete asked back; the panel stays.
    d.tap(Text::DeleteTrack.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::ConfirmDelete.name()), "asked once more");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::DeleteTrack.name()), "taken back");
    assert!(d.shows(Text::InstrumentPanel.name()), "the panel stays");

    let before = d.app.session().project().clone();
    let count = before.tracks().len();
    d.tap(Text::DeleteTrack.name());
    d.frame(Vec::new());
    d.tap(Text::ConfirmDelete.name());
    d.frame(Vec::new());
    let after = d.app.session().project();
    assert_eq!(after.tracks().len(), count - 1);
    assert!(!d.shows("Pluck"), "deleted");
    assert!(
        after
            .topology()
            .voice(before.tracks()[bass].target)
            .is_none(),
        "its voice went with it"
    );

    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(
        *d.app.session().project(),
        before,
        "undo gives the exact lane back"
    );
    assert_eq!(d.track("Pluck"), bass, "in its place");

    let saved = d.app.session().project().to_json();
    let mut again = Driver::with(Project::from_json(&saved).expect("a project"), window);
    again.frame(Vec::new());
    assert!(again.shows("Pluck"), "the name saves with the song");
}

/// D3: F2 opens the track's name with all of it picked, to type over.
/// Delete empties the picked steps; with none it asks, and pressed again
/// deletes the track. The question mark shows the keys and shuts them.
#[test]
fn keys_rename_and_delete_the_track_and_show_the_keys() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.key("F2", Modifiers::NONE);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert_eq!(d.focused().as_deref(), Some(Text::TrackName.name()));
    d.type_text("Pluck");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.on("Pluck"), "typed over the old name");
    d.key("KeyI", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(Text::InstrumentPanel.name()));

    // The picked steps go first; the track stays.
    let count = d.app.session().project().tracks().len();
    let lit = (0..16).find(|&n| d.lit(n)).expect("a lit pad");
    let pad = d.pad(lit);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    assert_eq!(d.picks(), [lit]);
    d.key("Delete", Modifiers::NONE);
    assert!(!d.lit(lit), "the picked step is empty");
    assert_eq!(d.app.session().project().tracks().len(), count);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());

    let before = d.app.session().project().clone();
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::ConfirmDelete.name()), "asked once more");
    assert_eq!(*d.app.session().project(), before);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::DeleteTrack.name()), "Escape takes it back");
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.app.session().project().tracks().len(), count - 1);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(*d.app.session().project(), before, "one undo step");

    d.key("Slash", Modifiers::SHIFT);
    d.frame(Vec::new());
    assert!(d.shows(Text::ResetKeys.name()), "the key list");
    d.key("Slash", Modifiers::SHIFT);
    d.frame(Vec::new());
    assert!(!d.shows(Text::ResetKeys.name()));
}

/// A held melodic step takes a chord on its Note bank, named as the
/// first version named them, and keeps it through a save and a reload;
/// a drum step has no chord.
#[test]
fn a_melodic_step_takes_a_chord_from_the_step_screen() {
    let window = vec2(1440.0, 900.0);
    let hold = |d: &mut Driver, n: usize| {
        let at = d.pad(n);
        d.fingers(&[(1, Phase::Down, at)]);
        d.idle(400.0);
        d.fingers(&[(1, Phase::Up, at)]);
        d.frame(Vec::new());
        d.tap("Note & condition bank");
        d.frame(Vec::new());
    };
    let mut d = Driver::sized(window);
    d.focus_track("Bass");
    if d.step_at(2).is_none() {
        d.tap_at(d.pad(2));
    }
    hold(&mut d, 2);
    let chord = "Held step chord";
    assert_eq!(d.node(chord).value(), Some("None"));
    d.focus_on(chord);
    for _ in 0..12 {
        d.key("ArrowUp", Modifiers::NONE);
    }
    d.frame(Vec::new());
    assert_eq!(d.node(chord).value(), Some("MIN7"));
    assert_eq!(d.step_at(2).map(|s| s.chord.clone()), Some(vec![3, 7, 10]));

    let saved = d.app.session().project().to_json();
    let mut d = Driver::with(Project::from_json(&saved).expect("a project"), window);
    d.focus_track("Bass");
    hold(&mut d, 2);
    assert_eq!(d.node(chord).value(), Some("MIN7"), "kept through a reload");
    d.key("Escape", Modifiers::NONE);

    d.focus_track("Kick");
    if d.step_at(0).is_none() {
        d.tap_at(d.pad(0));
    }
    hold(&mut d, 0);
    assert!(d.shows("Held step condition"), "on the Note bank");
    assert!(!d.shows(chord), "a drum step has no chord");
}
