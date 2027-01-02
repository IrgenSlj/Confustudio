//! The scenes on the strip: A and B, held to lock knobs into the scene on
//! each, and the fader that goes from one to the other. Where the fader
//! stands and whether the scenes are muted is the player's, never saved.

use confu_song::{BlockId, End, Project, morph};
use confu_widgets::strings::Text;
use egui::{Pos2, Ui, WidgetInfo, accesskit};

use super::{Part, Source, State, TAP_MS, clicks, draw, zone};
use crate::action::Action;
use crate::asks::Asks;
use crate::mode::Cx;
use crate::parts::Parts;
use crate::wheel;

/// Two taps this near each other, in milliseconds, are a double tap.
const DOUBLE_MS: f64 = 400.0;
/// How far the fader's cap goes from A to B, and half of what a finger
/// takes it by, in points.
pub const THROW: f32 = 102.6;
/// How far an arrow key moves the fader.
const KEY_STEP: f32 = 0.01;
/// How many of those a step of the wheel goes.
const WHEEL: f32 = 4.0;

/// What holds A and B, and where the fader stands.
#[derive(Default)]
pub struct Scenes {
    /// The ends held, the newest last.
    holds: Vec<(End, Source)>,
    /// The fingers on A and B, and when each landed.
    presses: Vec<(u64, End, f64)>,
    /// The last tap on A or B, and on the fader.
    tapped: Option<(End, f64)>,
    lifted: Option<f64>,
    /// The finger that moves the fader.
    slide: Option<Slide>,
    /// The fader: 0 at A, 1 at B.
    x: f32,
    muted: bool,
}

/// A finger on the fader.
struct Slide {
    hold: u64,
    /// Where the fader stood as it landed.
    rest: f32,
    /// Where it took the cap, in points, and whether it moves it yet.
    from: Pos2,
    moves: bool,
    /// Whether it went up or down the fader, which is no tap.
    strays: bool,
    /// When it landed.
    since: f64,
}

/// What a finger that lifts from the fader asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifted {
    Nothing,
    /// It tapped the fader while a scene was held.
    Mute,
}

impl Scenes {
    /// The end held now: the newest of two.
    pub fn end(&self) -> Option<End> {
        self.holds.last().map(|h| h.0)
    }

    /// Whether `end` is held.
    pub fn holds(&self, end: End) -> bool {
        self.holds.iter().any(|h| h.0 == end)
    }

    /// Where the fader stands, from A to B.
    pub fn x(&self) -> f32 {
        self.x
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    /// Mutes the scenes or lets them play; whether they are muted now.
    pub fn mute(&mut self) -> bool {
        self.muted = !self.muted;
        self.muted
    }

    /// What the fader makes of the params the two scenes hold.
    pub fn values(
        &self,
        project: &Project,
    ) -> impl Iterator<Item = ((BlockId, &'static str), f32)> + use<> {
        let moved = if self.muted {
            Vec::new()
        } else {
            morph(project, project.ends(), self.x)
        };
        moved.into_iter().map(|(block, id, v)| ((block, id), v))
    }

    /// A finger lands on `end` and holds it.
    pub fn press(&mut self, hold: u64, end: End, now_ms: f64) {
        self.holds.push((end, Source::Finger(hold)));
        self.presses.push((hold, end, now_ms));
    }

    /// The hold did something: a press that did is no tap.
    pub fn used(&mut self) {
        self.tapped = None;
        for press in &mut self.presses {
            press.2 = f64::NEG_INFINITY;
        }
    }

    /// Latches `end` until this is asked again.
    pub fn latch(&mut self, end: End) {
        let latch = (end, Source::Latch);
        if self.holds.contains(&latch) {
            self.holds.retain(|&h| h != latch);
        } else {
            self.holds.push(latch);
        }
    }

    /// Whether the finger `hold` is on A, B or the fader.
    pub fn has(&self, hold: u64) -> bool {
        self.presses.iter().any(|p| p.0 == hold)
            || self.slide.as_ref().is_some_and(|s| s.hold == hold)
    }

    pub fn idle(&self) -> bool {
        self.presses.is_empty() && self.slide.is_none()
    }

    /// Lets go of what is held; the fader stays where it is.
    pub fn release(&mut self) {
        self.holds.clear();
        self.presses.clear();
        self.slide = None;
    }

    /// A finger lands on the fader at `at`, in points: it takes over
    /// from any other, and nothing jumps.
    pub fn grab(&mut self, hold: u64, at: Pos2, now_ms: f64) {
        self.slide = Some(Slide {
            hold,
            rest: self.x,
            from: at,
            moves: false,
            strays: false,
            since: now_ms,
        });
    }

    /// The finger `hold` goes to `at`.
    pub fn moved(&mut self, hold: u64, at: Pos2, slop: f32) {
        let Some(slide) = self.slide.as_mut().filter(|s| s.hold == hold) else {
            return;
        };
        let gone = at.x - slide.from.x;
        slide.strays |= (at.y - slide.from.y).abs() >= slop;
        if !slide.moves {
            if gone.abs() < slop {
                return;
            }
            // It starts from here, so the cap does not jump.
            slide.moves = true;
            slide.from.x += slop * gone.signum();
        }
        self.x = (slide.rest + (at.x - slide.from.x) / THROW).clamp(0.0, 1.0);
    }

    /// The finger `hold` lifts, or is `called_off`: then the fader goes
    /// back to where it found it. A tap on a latched end lets it go, and
    /// two taps latch it; two on the fader centre it.
    pub fn lift(&mut self, hold: u64, called_off: bool, now_ms: f64) -> Lifted {
        self.holds.retain(|h| h.1 != Source::Finger(hold));
        if let Some(at) = self.presses.iter().position(|p| p.0 == hold) {
            let (_, end, since) = self.presses.remove(at);
            if !called_off && now_ms - since <= TAP_MS {
                let again = (self.tapped.take())
                    .is_some_and(|(on, at)| on == end && now_ms - at <= DOUBLE_MS);
                if again || self.holds.contains(&(end, Source::Latch)) {
                    self.latch(end);
                } else {
                    self.tapped = Some((end, now_ms));
                }
            }
        }
        let Some(slide) = self.slide.take_if(|s| s.hold == hold) else {
            return Lifted::Nothing;
        };
        if called_off {
            self.x = slide.rest;
        } else if !slide.moves && !slide.strays && now_ms - slide.since <= TAP_MS {
            if self.end().is_some() {
                self.used();
                return Lifted::Mute;
            }
            let again = self
                .lifted
                .take()
                .is_some_and(|at| now_ms - at <= DOUBLE_MS);
            if again {
                self.x = 0.5;
            } else {
                self.lifted = Some(now_ms);
            }
        }
        Lifted::Nothing
    }

    /// Moves the fader `by` arrow steps.
    pub fn step(&mut self, by: f32) {
        self.set(self.x + by * KEY_STEP);
    }

    /// Puts the fader at `x`.
    pub fn set(&mut self, x: f32) {
        self.x = x.clamp(0.0, 1.0);
    }
}

impl State {
    /// A or B, lit as strongly as the fader is near it, whole while it is
    /// held; or the fader between them.
    pub(super) fn scene_part(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        part: Part,
        parts: &Parts,
        asks: &mut Asks,
    ) {
        let at = (self.sheet, part);
        let project = cx.session.project();
        let muted = self.scenes.muted();
        if let Some(end) = part.end() {
            let name = [Text::SceneA, Text::SceneB][end.index()];
            let r = zone(ui, at, name, asks);
            let (held, scene) = (self.scenes.holds(end), project.ends()[end.index()]);
            let role = egui::Role::Button;
            r.widget_info(|| WidgetInfo::selected(role, true, held, name.name()));
            ui.ctx().accesskit_node_builder(r.id, |node| {
                node.set_description(Text::SceneIs.with(scene + 1));
                node.add_action(accesskit::Action::Click);
            });
            for _ in 0..clicks(ui, &r) {
                self.scenes.latch(end);
            }
            let x = self.scenes.x();
            let near = match end {
                _ if held => 1.0,
                _ if muted => 0.0,
                End::A => 1.0 - x,
                End::B => x,
            };
            draw::end(ui, at, near, (cx.tokens, parts));
            draw::number(ui, at, (scene + 1, near >= draw::DARK), cx.tokens);
            if r.has_focus() {
                draw::focus(ui, at, cx.tokens);
            }
            return;
        }
        let r = zone(ui, at, Text::MixerCrossfader, asks);
        let asked = ui.input(|i| {
            let n = |action| i.num_accesskit_action_requests(r.id, action) as f32;
            let set = i.accesskit_action_requests(r.id, accesskit::Action::SetValue);
            let set = set.filter_map(|request| match request.data {
                Some(accesskit::ActionData::NumericValue(v)) => Some(v as f32 / 100.0),
                _ => None,
            });
            let by = n(accesskit::Action::Increment) - n(accesskit::Action::Decrement);
            (by, set.last())
        });
        self.scenes
            .step(asked.0 + WHEEL * wheel::turns(ui, &r) as f32);
        if let Some(x) = asked.1 {
            self.scenes.set(x);
        }
        for _ in 0..clicks(ui, &r) {
            asks.actions.push(Action::MuteScenes);
        }
        let percent = f64::from(self.scenes.x() * 100.0).round();
        let name = Text::MixerCrossfader.name();
        r.widget_info(|| WidgetInfo::slider(true, percent, name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            let mut reads = Text::PercentIs.with(percent);
            if muted {
                reads = format!("{reads}, {}", Text::ScenesMuted.name());
            }
            node.set_value(reads);
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
            for action in [
                accesskit::Action::Click,
                accesskit::Action::SetValue,
                accesskit::Action::Increment,
                accesskit::Action::Decrement,
            ] {
                node.add_action(action);
            }
        });
        draw::cap(ui, self.sheet, (self.scenes.x(), !muted), parts);
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }
}
