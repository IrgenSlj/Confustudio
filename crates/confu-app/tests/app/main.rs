//! The app driven headless the way a person drives it: controls are found
//! by their accessible labels, pressed and dragged with a pointer or with
//! fingers, and what reaches a real engine is read back.

use confu_app::wire::note;
use confu_app::{App, Message, speaker};
use confu_dsp::loudness::Meter;
use confu_engine::status::{Gains, Status};
use confu_engine::{Engine, Patch, protocol};
use confu_sdk::Expr;
use confu_session::{Actor, Input, Session, State};
use confu_song::{Command, PatternId, Project, Scale, Shape, Slot, Step, TrackKind, descriptor};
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
use std::cell::OnceCell;

/// How far a finger goes, in the page's pixels, before a control follows it.
const SLOP: f32 = confu_surface::SLOP;

/// The mouse's contact, as the page names it.
const MOUSE: u64 = 1;

/// The app, a real engine fed its messages, the newest accessibility
/// tree, and what the page was told.
struct Driver {
    app: App,
    engine: Engine,
    loaded: Option<Patch>,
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
    /// What the page was given of the studio to keep.
    studio: Vec<String>,
    /// The song's journal as the page stores it, a segment an entry.
    stored: Vec<Vec<u8>>,
    /// The window, in the page's pixels.
    window: Vec2,
    /// The notes sent the engine: slot, on, pitch, velocity.
    notes: Vec<(u16, bool, f32, f32)>,
    /// The held notes' shapes sent: slot, dimension, pitch, value.
    shapes: Vec<(u16, Expr, f32, f32)>,
    /// The note repeats sent: slot, ticks, pattern; and the songs loaded.
    repeated: Vec<(u16, f32, u16)>,
    loads: usize,
    /// How many songs were loaded as each held param was let go.
    freed: Vec<usize>,
    /// The selected tracks the engine was told, in order.
    selected: Vec<Option<u32>>,
    /// Hears what the engine plays, once a test sets it.
    meter: Option<Box<Meter>>,
    /// The left speaker's samples, once a test starts it.
    tape: Option<Vec<f32>>,
    /// The last frame's shapes, in paint order, and the pixels in a point.
    drawn: (Vec<egui::epaint::ClippedShape>, f32),
    /// Their meshes, once a test asks for them ([`Self::painted`]).
    meshes: OnceCell<Vec<egui::ClippedPrimitive>>,
}

/// `project` with its first song in A minor.
fn in_a_minor(mut project: Project) -> Project {
    let song = project.songs()[0].id;
    let scale = Some(Scale {
        key: 9,
        shape: Shape::Minor,
    });
    (Command::SetScale { song, scale }.apply(&mut project)).expect("a song");
    project
}

impl Driver {
    fn new() -> Self {
        Self::sized(vec2(1024.0, 768.0))
    }

    /// A driver with the mixer in the middle, a strip a track.
    fn in_mixer() -> Self {
        let mut d = Self::new();
        d.key("KeyE", Modifiers::NONE);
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
            loaded: None,
            time: 0.0,
            nodes: Vec::new(),
            focus: None,
            again: None,
            themes: Vec::new(),
            fulls: 0,
            kept: Vec::new(),
            studio: Vec::new(),
            stored: Vec::new(),
            window,
            notes: Vec::new(),
            shapes: Vec::new(),
            repeated: Vec::new(),
            loads: 0,
            freed: Vec::new(),
            selected: Vec::new(),
            meter: None,
            tape: None,
            drawn: (Vec::new(), 1.0),
            meshes: OnceCell::new(),
        };
        d.engine.prepare_watch();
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
        let (mut frame, shapes) = self.app.drawn(RawInput {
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
        self.drawn = (shapes, frame.pixels_per_point);
        self.meshes.take();
        self.themes.extend(frame.theme);
        self.fulls += u32::from(frame.full);
        self.kept.extend(frame.settings);
        self.studio.extend(frame.studio);
        let saved = self.app.saved();
        self.stored.extend(saved.segment);
        if !saved.journal.is_empty() {
            let newest = self.stored.last_mut().expect("a segment first");
            newest.extend(saved.journal);
        }
        for message in self.app.messages() {
            match message {
                Message::Load(text) => {
                    let patch = self.engine.receive(&text).expect("a patch");
                    self.loads += 1;
                    self.loaded = patch.or(self.loaded.take());
                }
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
                            protocol::Op::Repeat {
                                slot,
                                interval,
                                pattern,
                            } => self.repeated.push((slot, interval, pattern)),
                            protocol::Op::Hold { value: None, .. } => {
                                self.freed.push(self.loads);
                            }
                            _ => {}
                        }
                    }
                    assert!(protocol::apply(&mut self.engine, &bytes).is_ok());
                }
            }
        }
    }

    /// The last frame's meshes, in paint order: made when a test looks at
    /// them, as they take a third of a frame.
    fn painted(&self) -> &[egui::ClippedPrimitive] {
        let (shapes, per_point) = &self.drawn;
        (self.meshes).get_or_init(|| self.app.triangles(shapes.clone(), *per_point))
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
        let opaque: Vec<_> = (self.painted().iter())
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

    /// The plain colours the last frame laid at `p`, the lowest first:
    /// words and pictures, which come from a texture, do not count.
    fn colours_at(&self, p: Pos2) -> impl DoubleEndedIterator<Item = Color32> {
        let side = move |a: Pos2, b: Pos2| (b - a).rot90().dot(p - a);
        (self.painted().iter())
            .filter_map(move |c| match &c.primitive {
                egui::epaint::Primitive::Mesh(m) if c.clip_rect.contains(p) => Some(m),
                _ => None,
            })
            .flat_map(|m| {
                (m.indices.chunks(3)).map(|t| [0, 1, 2].map(|i| m.vertices[t[i] as usize]))
            })
            .filter(|t| t.iter().all(|v| v.uv == egui::epaint::WHITE_UV))
            .filter(move |[a, b, c]| {
                let s = [side(a.pos, b.pos), side(b.pos, c.pos), side(c.pos, a.pos)];
                s.iter().all(|&s| s >= 0.0) || s.iter().all(|&s| s <= 0.0)
            })
            .map(|[a, ..]| a.color)
    }

    /// The last plain colour the last frame painted opaque at `p`.
    fn colour_at(&self, p: Pos2) -> Color32 {
        (self.colours_at(p).rfind(|c| c.a() == 255)).unwrap_or(Color32::TRANSPARENT)
    }

    /// The control named `label`, by its own label or a visible label
    /// beside it. Of several, one that does something comes before a group of
    /// that name, and then the lowest: what opens, opens beneath the glass.
    /// The tree's own order is by chance.
    fn node(&self, label: &str) -> &Node {
        let place = |n: &Node| {
            let (x, y) = n.bounds().map_or((0.0, 0.0), |b| (b.x0, b.y0));
            (n.role() != Role::Group, y, x)
        };
        self.nodes
            .iter()
            .map(|(_, n)| n)
            .filter(|n| self.name(n).as_deref() == Some(label))
            .max_by(|a, b| place(a).partial_cmp(&place(b)).expect("bounds are numbers"))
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

    /// The mixer strip that track `n` plays through: tracks that share a
    /// channel share one, the kit's.
    fn strip(&self, n: usize) -> &str {
        let tracks = self.app.session().project().tracks();
        let shared = tracks.iter().filter(|t| t.target == tracks[n].target);
        if shared.count() > 1 {
            Text::Kit.name()
        } else {
            &tracks[n].name
        }
    }

    /// The label of track `n`'s fader.
    fn level(&self, n: usize) -> String {
        Text::Level.with(self.strip(n))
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
        for _ in 0..200 {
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

    /// The labels that say something, for a failure to tell of.
    fn foot(&self) -> Vec<String> {
        let labels = self.nodes.iter().filter(|(_, n)| n.role() == Role::Label);
        labels.filter_map(|(_, n)| self.name(n)).collect()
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

    /// Brings the control named `label` in sight, as the keyboard's walk
    /// to it does.
    fn bring(&mut self, label: &str) {
        self.assist(label, Action::Focus, None);
        for _ in 0..3 {
            self.frame(Vec::new());
        }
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
        let status = self.play(frames);
        self.app.status(status, self.time * 1000.0);
        self.frame(Vec::new());
        status.peak[0]
    }

    /// Plays `frames` of the engine: its status then, which the app has yet
    /// to be given.
    fn play(&mut self, frames: usize) -> Status {
        let (mut left, mut right) = (vec![0.0; 128], vec![0.0; 128]);
        let mut peak = 0.0_f32;
        for n in (0..frames).step_by(128) {
            let n = (frames - n).min(128);
            self.engine.process(&mut left[..n], &mut right[..n]);
            if let Some(meter) = &mut self.meter {
                meter.process(&left[..n], &right[..n]);
            }
            if let Some(tape) = &mut self.tape {
                tape.extend(&left[..n]);
            }
            peak = (left[..n].iter().chain(&right[..n])).fold(peak, |p, x| p.max(x.abs()));
        }
        let mut status = Status {
            flags: if self.engine.playing() {
                confu_engine::status::PLAYING
            } else {
                0
            },
            ticks: self.engine.playhead(),
            peak: [peak; 2],
            ..Status::default()
        };
        self.engine.playheads(&mut status.playheads);
        self.engine.take_levels(&mut status.levels);
        self.engine.gains(&mut status.gains);
        status.bands = self.engine.bands();
        status.loudness = self.engine.loudness();
        status.sight = self.engine.sight();
        self.engine.heard(&mut status.heard);
        status.trip = self.engine.trip();
        status.tracks = self.engine.tracks();
        status.led = self.engine.led();
        status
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

    /// Unfolds the track's actions in the instrument panel.
    fn unfold(&mut self) {
        self.frame(Vec::new());
        self.bring(Text::ShowTrackActions.name());
        self.tap(Text::ShowTrackActions.name());
        self.idle(50.0);
    }

    /// Focuses the track named `name` from its digit key.
    fn focus_track(&mut self, name: &str) {
        let digit = format!("Digit{}", self.track(name) + 1);
        self.key(&digit, Modifiers::NONE);
    }

    /// Shows the returns, by the master's key, and takes the track that was
    /// in hand back.
    fn open_returns(&mut self) {
        let project = self.app.session().project();
        let track = self.app.session().selection().track();
        let track = project.tracks().iter().find(|t| Some(t.seq) == track);
        let name = track.expect("a selected track").name.clone();
        self.key("Digit0", Modifiers::NONE);
        self.key("Digit0", Modifiers::NONE);
        self.focus_track(&name);
        self.frame(Vec::new());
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
        reach: 0.0,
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

/// The names of the tracks, in order.
fn names(d: &Driver) -> Vec<String> {
    let tracks = d.app.session().project().tracks();
    tracks.iter().map(|t| t.name.clone()).collect()
}

mod acid;
mod actions;
mod automation;
mod bay;
mod curves;
mod deck;
mod deck_key;
mod desk;
mod dice;
mod edges;
mod edits;
mod exports;
mod faders;
mod fine;
mod foot;
mod gestures;
mod groups;
mod hand;
mod held;
mod home;
mod insert;
mod keyboard;
mod keys;
mod kit;
mod knobs;
mod lanes;
mod learn;
mod link;
mod master;
mod midi;
mod mixer;
mod moves;
mod pads;
mod panels;
mod pedals;
mod perform;
mod piano;
mod picture;
mod pinned;
mod play_through;
mod presets;
mod rack;
mod reach;
mod recording;
mod returns;
mod roll;
mod roll_tracks;
mod saving;
mod scenes;
mod screen;
mod sections;
mod settings;
mod share;
mod signature;
mod sliders;
mod slides;
mod song_map;
mod sounds;
mod source;
mod spoken;
mod strings;
mod stripe;
mod studio;
mod synth_faces;
mod tape;
mod track_play;
mod tracks;
mod trailer;
mod transport;
mod trips;
mod tuner;
mod waves;
mod zoom;
