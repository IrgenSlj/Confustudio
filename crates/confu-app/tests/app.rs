//! The app driven headless the way a person drives it: controls are found
//! by their accessible labels, pressed and dragged with a pointer, and
//! what reaches a real engine is read back.

use confu_app::{App, Message};
use confu_engine::{Engine, Patch, protocol};
use confu_session::{Input, State};
use confu_song::{Project, Slot, descriptor};
use egui::accesskit::{Node, NodeId, Role};
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

/// The app, a real engine fed its messages, and the newest accessibility
/// tree.
struct Driver {
    app: App,
    engine: Engine,
    time: f64,
    nodes: Vec<(NodeId, Node)>,
}

impl Driver {
    fn new() -> Self {
        let mut d = Self {
            app: App::new(Project::legacy_factory()),
            engine: Engine::new(&confu_modules::MODULES, 48_000.0, 128),
            time: 0.0,
            nodes: Vec::new(),
        };
        // The first frame lays out; presses hit what it laid out.
        d.frame(Vec::new());
        d
    }

    /// One display frame with `events`; feeds the engine what it queued.
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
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
        }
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

    fn down(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at), button(at, true)]);
    }

    fn up(&mut self, at: Pos2) {
        self.frame(vec![button(at, false)]);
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
            self.frame(vec![Event::PointerMoved(
                from + vec2(dx * k as f32 / 8.0, 0.0),
            )]);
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
    d.frame(vec![Event::PointerMoved(from + vec2(-40.0, 0.0))]);
    for _ in 0..180 {
        d.frame(Vec::new());
    }
    d.frame(vec![Event::PointerMoved(from + vec2(-80.0, 0.0))]);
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
