//! The contract a view in the middle or in a drawer keeps (D4). It reads
//! the session and hands back actions, which the App applies after; its
//! own state lives on the App, kept while hidden and never saved.

use confu_engine::status::Status;
use confu_session::{Session, SessionError};
use confu_widgets::tokens::Tokens;
use egui::{Pos2, Rect, Ui};

use crate::app::{Action, Export};
use crate::control::Locks;
use crate::mic::Mic;
use crate::mixer;
use crate::panel::{self, Panels};
use crate::perform::Share;
use crate::play::{Modes, Sounding};
use crate::seq::{self, Focus};
use crate::settings::Settings;
use crate::studies::Studies;
use crate::taps::Taps;
use crate::trips::Trips;
use crate::view::Asks;

/// A view in the middle or in a drawer. `Self` is its own state.
pub trait Mode {
    /// Draws it in `rect`, asking for actions.
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks);

    /// Whether the zone `owner` is its own.
    fn owns(&self, _owner: u64) -> bool {
        false
    }

    /// Whether the finger `hold` is on it.
    fn has(&self, _hold: u64) -> bool {
        false
    }

    /// A finger's record on one of its zones, at a time in milliseconds.
    fn finger(&mut self, _cx: &Cx, _finger: (Finger, f64), _out: &mut Vec<Action>) {}

    /// Time passing to `now_ms`, between records.
    fn tick(&mut self, _cx: &Cx, _now_ms: f64, _out: &mut Vec<Action>) {}

    /// Whether no finger is on it; while one is, frames keep coming.
    fn idle(&self) -> bool {
        true
    }
}

/// What a mode reads: the song and what plays it.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    /// The song, its selection and its transport.
    pub session: &'a Session,
    /// The look.
    pub tokens: &'a Tokens,
    /// Another for every other look, [`Look::id`].
    ///
    /// [`Look::id`]: crate::look::Look
    pub look: u64,
    /// The icons.
    pub icons: &'a confu_widgets::vector::Icons,
    /// The function keys' modes.
    pub modes: &'a Modes,
    /// The keys sounding.
    pub sounding: &'a Sounding,
    /// What is known of the song's recordings.
    pub studies: &'a Studies,
    /// The recording that plays to be cut where it is tapped.
    pub taps: Option<&'a Taps>,
    /// What the engine last said, while it is fresh.
    pub engine: Option<&'a Status>,
    /// The device's settings.
    pub settings: &'a Settings,
    /// The playing step selected for editing on the instrument panel.
    pub held: Option<crate::control::Held>,
    /// The scene held on the performance strip: every knob locks into it.
    pub scene: Option<usize>,
    /// Points a finger goes before it slides rather than taps.
    pub slop: f32,
    /// What made broken sound of late, for the lights.
    pub trips: &'a Trips,
    /// How far the song is as sound.
    pub export: Export,
    /// How far the take SHARE asked for is.
    pub share: Share,
    /// How far the microphone's recording is.
    pub mic: Mic,
}

impl Cx<'_> {
    /// What the instrument's knobs lock while it is held: the scene, or
    /// else the step.
    pub fn locks(&self) -> Option<Locks> {
        let step = self.held.map(Locks::Step);
        self.scene.map(Locks::Scene).or(step)
    }

    /// The step under the focused track's playhead, in the pattern shown.
    pub fn playing(&self) -> Option<usize> {
        let (focus, status) = Focus::of(self.session).zip(self.engine)?;
        focus.playing(self.session.project(), status)
    }
}

/// What the middle shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    /// The focused track's steps on the pads.
    #[default]
    Sequencer,
    /// The focused track's notes on a piano roll.
    Roll,
    /// A strip a track.
    Mixer,
    /// The pattern bank and the songs.
    Project,
    /// The focused track's lanes and LFOs.
    Automation,
}

/// Every mode's state, kept while hidden and never saved, and which one
/// the middle shows.
#[derive(Default)]
pub struct Views {
    /// What the middle shows.
    pub area: Area,
    /// The sequencer.
    pub seq: seq::State,
    /// The piano roll.
    pub roll: crate::roll::State,
    /// The mixer.
    pub mixer: mixer::State,
    /// The pattern bank and the songs.
    pub project: crate::project::State,
    /// The lanes and LFOs.
    pub automation: crate::automation::State,
    /// Which side panels are open.
    pub panels: Panels,
    /// The keys that open them, as last drawn: a panel shut takes the
    /// focus back to its key.
    pub keys: Option<[egui::Id; 2]>,
    /// The key to take the focus once its panel has shut: a drawer's
    /// veil keeps it in the drawer while it shows.
    pub refocus: Option<egui::Id>,
    /// The screen's slider wheel.
    pub wheel: crate::sliders::Wheel,
    /// The instrument panel.
    pub instrument: panel::Instrument,
    /// The effects rack.
    pub effects: crate::rack::Effects,
    /// The board-drawn faces' controls.
    pub faces: crate::faces::State,
    /// The performance strip over the pads.
    pub perform: crate::perform::State,
}

impl Views {
    /// The mode the middle shows.
    pub fn shown(&mut self) -> &mut dyn Mode {
        match self.area {
            Area::Sequencer => &mut self.seq,
            Area::Roll => &mut self.roll,
            Area::Mixer => &mut self.mixer,
            Area::Project => &mut self.project,
            Area::Automation => &mut self.automation,
        }
    }

    fn each(&self) -> [&dyn Mode; 9] {
        [
            &self.seq,
            &self.roll,
            &self.mixer,
            &self.project,
            &self.automation,
            &self.instrument,
            &self.effects,
            &self.faces,
            &self.perform,
        ]
    }

    fn all(&mut self) -> [&mut dyn Mode; 9] {
        [
            &mut self.seq,
            &mut self.roll,
            &mut self.mixer,
            &mut self.project,
            &mut self.automation,
            &mut self.instrument,
            &mut self.effects,
            &mut self.faces,
            &mut self.perform,
        ]
    }

    /// Whether the zone `owner` is a mode's.
    pub fn owns(&self, owner: u64) -> bool {
        self.each().iter().any(|m| m.owns(owner))
    }

    /// Whether the finger `hold` is on a mode, shown or not.
    pub fn has(&self, hold: u64) -> bool {
        self.each().iter().any(|m| m.has(hold))
    }

    /// Gives a finger's record to the mode that owns the zone it landed
    /// on, or that it is on.
    pub fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        let takes = |m: &&mut dyn Mode| match finger {
            Finger::Down { owner, .. } => m.owns(owner),
            Finger::Move { hold, .. } | Finger::Up { hold } | Finger::Cancel { hold } => {
                m.has(hold)
            }
        };
        if let Some(mode) = self.all().into_iter().find(takes) {
            mode.finger(cx, (finger, now_ms), out);
        }
    }

    /// Time passing to `now_ms`, for every mode.
    pub fn tick(&mut self, cx: &Cx, now_ms: f64, out: &mut Vec<Action>) {
        for mode in self.all() {
            mode.tick(cx, now_ms, out);
        }
    }

    /// Whether no finger is on any mode.
    pub fn idle(&self) -> bool {
        self.each().iter().all(|m| m.idle())
    }
}

/// What became of one action.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Something changed.
    Changed,
    /// Nothing changed: it was so already, or it lay out of reach.
    Same,
    /// The session would not have it.
    Refused(SessionError),
}

impl Outcome {
    /// The outcome of a session call.
    pub fn of(done: Result<bool, SessionError>) -> Self {
        match done {
            Ok(true) => Self::Changed,
            Ok(false) => Self::Same,
            Err(e) => Self::Refused(e),
        }
    }
}

/// A kernel record on a zone a view owns, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finger {
    /// The finger `hold` landed on the zone `owner`.
    Down {
        /// The finger.
        hold: u64,
        /// The zone.
        owner: u64,
        /// Where.
        at: Pos2,
    },
    /// It moved.
    Move {
        /// The finger.
        hold: u64,
        /// Where to.
        at: Pos2,
    },
    /// It lifted.
    Up {
        /// The finger.
        hold: u64,
    },
    /// It was called off: what it did comes back.
    Cancel {
        /// The finger.
        hold: u64,
    },
}

/// One mode run alone on a fixed song, with no engine: what it asks for and
/// the accessibility tree it draws (D4). D6's tree tests start from here.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pull::{self, Pulls};
    use confu_song::{Command, Project};
    use confu_surface::{Hold, Point};
    use confu_widgets::strings::Text;
    use confu_widgets::tokens::{STUDIO, Tokens};
    use egui::accesskit::{self, ActionRequest, Node, NodeId, TreeId};
    use egui::{Context, Event, RawInput, vec2};

    const MOUSE: Hold = Hold(1);

    /// Where a mode draws: the device's middle, in points.
    const MIDDLE: Rect = Rect::from_min_max(Pos2::new(40.0, 120.0), Pos2::new(840.0, 540.0));

    pub(crate) struct Harness {
        ctx: Context,
        pub(crate) session: Session,
        tokens: Tokens,
        icons: confu_widgets::vector::Icons,
        modes: Modes,
        sounding: Sounding,
        /// The mouse's drag, as the kernel follows it.
        pulls: Pulls,
        /// The device's settings.
        pub(crate) settings: Settings,
        /// How far the song is as sound.
        pub(crate) export: Export,
        /// The newest tree's nodes.
        pub(crate) nodes: Vec<(NodeId, Node)>,
        /// The owners of the controls fingers hold, and the words drawn.
        pub(crate) held: Vec<u64>,
        pub(crate) words: Vec<String>,
    }

    impl Harness {
        pub(crate) fn new() -> Self {
            let ctx = Context::default();
            ctx.enable_accesskit();
            let tokens = Tokens::built_in(STUDIO).expect("the built-in tokens read");
            crate::app::dress(&ctx, &tokens, true);
            Self {
                ctx,
                session: Session::new(Project::legacy_factory()),
                tokens,
                icons: confu_widgets::vector::Icons::built_in().expect("the built-in icons read"),
                modes: Modes::default(),
                sounding: Sounding::default(),
                pulls: Pulls::default(),
                settings: Settings::default(),
                export: Export::Idle,
                nodes: Vec::new(),
                held: Vec::new(),
                words: Vec::new(),
            }
        }

        /// One frame of `mode` with `events`: the actions it asked for.
        fn frame(&mut self, mode: &mut dyn Mode, events: Vec<Event>) -> Vec<Action> {
            self.frame_in(mode, MIDDLE, events)
        }

        /// One frame of `mode` drawn in `rect`.
        pub(crate) fn frame_in(
            &mut self,
            mode: &mut dyn Mode,
            rect: Rect,
            events: Vec<Event>,
        ) -> Vec<Action> {
            self.pull(&events);
            let cx = Cx {
                session: &self.session,
                tokens: &self.tokens,
                look: 0,
                icons: &self.icons,
                modes: &self.modes,
                sounding: &self.sounding,
                studies: &Studies::default(),
                taps: None,
                engine: None,
                settings: &self.settings,
                held: None,
                scene: None,
                slop: confu_surface::SLOP,
                trips: &Trips::default(),
                export: self.export,
                share: Share::Idle,
                mic: Mic::Off,
            };
            let mut asks = Asks {
                held: self.held.clone(),
                ..Asks::default()
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(880.0, 600.0)).union(rect)),
                events,
                ..RawInput::default()
            };
            let mut output = self
                .ctx
                .run_ui(input, |ui| mode.show(&cx, ui, rect, &mut asks));
            self.pulls.settle();
            output.textures_delta.clear();
            self.words = (output.shapes.iter())
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            if let Some(update) = output.platform_output.accesskit_update {
                self.nodes = update.nodes;
            }
            asks.actions
        }

        /// Follows the mouse on what the last frame drew that drags.
        fn pull(&mut self, events: &[Event]) {
            let point = |p: Pos2| Point::new(p.x, p.y);
            for event in events {
                match *event {
                    Event::PointerButton {
                        pos, pressed: true, ..
                    } => {
                        let on = self.ctx.viewport(|v| {
                            let widgets = &v.prev_pass.widgets;
                            let all = widgets.layer_ids().flat_map(|l| widgets.get_layer(l));
                            all.filter(|w| w.sense.senses_drag() && w.interact_rect.contains(pos))
                                .last()
                                .map(|w| w.id.value())
                        });
                        if let Some(owner) = on {
                            self.pulls.begin(MOUSE, owner, point(pos));
                        }
                    }
                    Event::PointerButton { .. } => self.pulls.end(MOUSE, pull::State::Dropped),
                    Event::PointerMoved(at) => self.pulls.moved(MOUSE, point(at)),
                    _ => {}
                }
            }
            self.pulls.show(&self.ctx, 1.0);
        }

        /// A node's name: its own label, or a visible label beside it.
        pub(crate) fn name(&self, node: &Node) -> Option<String> {
            node.label().map(str::to_owned).or_else(|| {
                let by = node.labelled_by().first()?;
                let (_, label) = self.nodes.iter().find(|(id, _)| id == by)?;
                label.value().map(str::to_owned)
            })
        }

        /// The node named `label`.
        pub(crate) fn node(&self, label: &str) -> NodeId {
            (self.nodes.iter())
                .find(|(_, n)| self.name(n).as_deref() == Some(label))
                .map(|(id, _)| *id)
                .unwrap_or_else(|| panic!("no control labelled {label:?}"))
        }

        /// The node with `role` named `label`, if one is drawn.
        pub(crate) fn find(&self, label: &str, role: accesskit::Role) -> Option<&Node> {
            (self.nodes.iter())
                .find(|(_, n)| n.role() == role && self.name(n).as_deref() == Some(label))
                .map(|(_, n)| n)
        }

        /// The names of the buttons drawn, in reading order: by rows,
        /// then left to right.
        pub(crate) fn buttons(&self) -> Vec<String> {
            let mut all: Vec<_> = (self.nodes.iter())
                .filter(|(_, n)| n.role() == accesskit::Role::Button)
                .filter_map(|(_, n)| Some((n.bounds()?.origin(), self.name(n)?)))
                .collect();
            all.sort_by(|(a, _), (b, _)| (a.y, a.x).partial_cmp(&(b.y, b.x)).expect("drawn"));
            all.into_iter().map(|(_, name)| name).collect()
        }

        /// A screen reader's click on the control named `label`.
        pub(crate) fn click(&self, label: &str) -> Vec<Event> {
            vec![Event::AccessKitActionRequest(ActionRequest {
                action: accesskit::Action::Click,
                target_tree: TreeId::ROOT,
                target_node: self.node(label),
                data: None,
            })]
        }
    }

    #[test]
    fn pattern_d4_every_mode_names_each_control_it_draws() {
        let mut h = Harness::new();
        let takes = [
            accesskit::Action::Click,
            accesskit::Action::SetValue,
            accesskit::Action::Increment,
            accesskit::Action::Decrement,
        ];
        for (n, mode) in Views::default().all().into_iter().enumerate() {
            h.frame(mode, Vec::new());
            let controls =
                (h.nodes.iter()).filter(|(_, node)| takes.iter().any(|&a| node.supports_action(a)));
            let nameless: Vec<_> = controls
                .filter(|(_, node)| h.name(node).is_none_or(|s| s.is_empty()))
                .map(|(_, node)| (node.role(), node.value().map(str::to_owned)))
                .collect();
            assert!(!h.nodes.is_empty(), "mode {n} draws a tree");
            assert!(
                nameless.is_empty(),
                "mode {n} has nameless controls: {nameless:?}"
            );
        }
    }

    #[test]
    fn pattern_d4_a_screen_reader_click_on_a_pad_toggles_its_step() {
        let mut h = Harness::new();
        let mut seq = seq::State::default();
        assert!(
            h.frame(&mut seq, Vec::new()).is_empty(),
            "drawing asks nothing"
        );
        let click = Event::AccessKitActionRequest(ActionRequest {
            action: accesskit::Action::Click,
            target_tree: TreeId::ROOT,
            target_node: h.node(&Text::Pad.with(3)),
            data: None,
        });
        let asked = h.frame(&mut seq, vec![click]);
        let focus = Focus::of(&h.session).expect("a track in focus");
        let toggle: Command = focus.toggle(2, &h.modes);
        assert_eq!(asked, vec![Action::Edit(toggle)]);
    }
}
