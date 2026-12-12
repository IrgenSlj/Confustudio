//! The app driven headless the way a person drives it: controls are found
//! by their accessible labels, pressed and dragged with a pointer or with
//! fingers, and what reaches a real engine is read back.

use confu_app::{App, Message};
use confu_engine::{Engine, Patch, protocol};
use confu_session::{Input, State};
use confu_song::{Project, Slot, descriptor};
use confu_surface::{Phase, Point, Touch};
use confu_widgets::strings::Text;
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
use egui::accesskit::{Action, ActionData, ActionRequest, Live, Node, NodeId, Role, TreeId};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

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
    /// Whether the last frame asked for another.
    again: bool,
    /// The looks the page was told to keep, in order.
    themes: Vec<&'static str>,
}

impl Driver {
    fn new() -> Self {
        let mut d = Self {
            app: App::new(Project::legacy_factory()),
            engine: Engine::new(&confu_modules::MODULES, 48_000.0, 128),
            time: 0.0,
            nodes: Vec::new(),
            focus: None,
            again: false,
            themes: Vec::new(),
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
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 768.0))),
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
        self.themes.extend(frame.theme);
        for message in self.app.messages() {
            match message {
                Message::Load(text) => self
                    .engine
                    .load(&Patch::from_json(&text, &confu_modules::MODULES).expect("a patch")),
                Message::Records(bytes) => {
                    assert!(protocol::apply(&mut self.engine, &bytes).is_ok());
                }
            }
        }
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

    fn centre(&self, label: &str) -> Pos2 {
        let b = self.node(label).bounds().expect("a control has bounds");
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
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
        self.frame(vec![event(true)]);
        self.frame(vec![event(false)]);
    }

    /// Tabs to the control named `label`.
    fn focus_on(&mut self, label: &str) {
        for _ in 0..40 {
            let focused = (self.nodes.iter()).find(|(id, _)| Some(*id) == self.focus);
            if focused.is_some_and(|(_, n)| self.name(n).as_deref() == Some(label)) {
                return;
            }
            self.key("Tab", Modifiers::NONE);
        }
        panic!("Tab never reaches {label:?}");
    }

    /// Whether anything is named or reads `text`.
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
        self.down(at);
        self.up(at);
    }

    /// Drags from a control's centre by `dx` points, in steps.
    fn drag(&mut self, label: &str, dx: f32) {
        let from = self.centre(label);
        self.down(from);
        for k in 1..=8 {
            self.moved(from + vec2(dx * k as f32 / 8.0, 0.0));
        }
        self.up(from + vec2(dx, 0.0));
    }

    /// The mixer's engine value of `param`.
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

#[test]
fn a_fader_drag_reaches_the_engine_and_undoes_in_one_step() {
    let mut d = Driver::new();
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
    let mut d = Driver::new();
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
    let mut d = Driver::new();
    let name = d.app.session().project().tracks()[0].name.clone();
    assert_eq!(d.mixer("ch1_mute"), 0.0);
    d.tap(&format!("{name} mute"));
    assert_eq!(d.mixer("ch1_mute"), 1.0);
    let tempo = d.engine.tempo();
    d.drag("Tempo", 40.0);
    assert!(d.engine.tempo() > tempo, "{tempo} → {}", d.engine.tempo());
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

/// D2: the newest finger on a fader takes over from where it stands, with
/// no jump; the earlier one goes idle; the whole hold is one step. A tap
/// that does not move leaves no step at all.
#[test]
fn pattern_d2_a_second_finger_takes_over_a_fader_in_one_step() {
    let mut d = Driver::new();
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
    let mut d = Driver::new();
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
    let mut d = Driver::new();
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
    let mut d = Driver::new();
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
}

/// D3: keys run the transport and the history, by their place on the
/// keyboard.
#[test]
fn pattern_d3_keys_play_and_undo() {
    let mut d = Driver::new();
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

/// CONFU brings the device home: a greeting is said, a status read out
/// once while it flashes, then goes, and frames stop. Each is the next of
/// its list, stopped or playing. The music plays on and the song is not
/// touched.
#[test]
fn home_greets_and_keeps_the_sound() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    d.tap(Text::Confu.name());
    let status = d.node_reading(Text::HelloFriend.name());
    assert_eq!(status.role(), Role::Status);
    assert_eq!(status.live(), Some(Live::Polite));
    d.idle(200.0);
    assert!(
        d.shows(Text::HelloFriend.name()),
        "one status while it blinks"
    );
    assert!(d.again, "frames come while it flashes");
    d.idle(1500.0);
    assert!(!d.shows(Text::HelloFriend.name()), "gone after its time");
    assert!(!d.again, "and frames stop");

    d.tap(Text::Confu.name());
    assert!(d.shows(Text::LetsCook.name()));
    d.tap(Text::Confu.name());
    assert!(d.shows(Text::HelloFriend.name()));

    d.tap(Text::Play.name());
    d.tap(Text::Confu.name());
    assert!(d.shows(Text::IFeelYou.name()));
    d.tap(Text::Confu.name());
    assert!(d.shows(Text::Harder.name()));
    assert!(d.playing(), "the music plays on");
    assert_eq!(*d.app.session().project(), song);
}

/// Home lets go of the focus, so the keys go back to the device.
#[test]
fn home_lets_go_of_the_focus() {
    let mut d = Driver::new();
    d.focus_on(Text::Confu.name());
    d.key("Space", Modifiers::NONE);
    assert!(d.shows(Text::HelloFriend.name()), "the key pressed CONFU");
    d.key("Space", Modifiers::NONE);
    assert!(d.playing(), "Space is the device's again");
}
