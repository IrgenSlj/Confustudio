//! The performance strip over the pads (TOUCH.md): the stick, the tempo and
//! swing knobs, and the keys held to play. What they do is live: the engine
//! hears it beside the song ([`Performance`]) and the song never keeps it.
//!
//! FILL plays the steps set to it while it is held. REPEAT and ARP hold the
//! master while the song plays, and while it is stopped or records a tap
//! switches them for the notes played on the selected track; a drag steps
//! their rate, and sideways on ARP its style. The stick bends a melodic
//! track's sound, or filters and crushes the master for a drum, and springs
//! back.

use std::collections::BTreeMap;

use confu_sdk::PPQ;
use confu_session::{Session, State as Transport};
use confu_song::{BlockId, Project, Track, TrackKind};
use confu_surface::Policy;
use confu_widgets::strings::Text;
use egui::accesskit;
use egui::{Event, Id, Pos2, Rect, Response, Sense, Ui, UiBuilder, Vec2, WidgetInfo, vec2};

use crate::app::Action;
use crate::control::{Control, Dial, Sideways, Target};
use crate::keys;
use crate::mode::{Cx, Finger, Mode};
use crate::parts::Parts;
use crate::pedal;
use crate::view::{self, Asks};

mod draw;
mod taps;

use draw::{Sheet, Side};
use taps::Taps;

/// A key of the strip that plays while it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Fill,
    Repeat,
    Arp,
}

/// A part of the strip, in the order Tab takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Stick,
    Tempo,
    Swing,
    Key(Key),
    Keep,
    SceneA,
    Fader,
    SceneB,
}

/// The parts that take fingers as zones.
const ZONES: [Part; 8] = [
    Part::Stick,
    Part::Key(Key::Fill),
    Part::Key(Key::Repeat),
    Part::Key(Key::Arp),
    Part::Keep,
    Part::SceneA,
    Part::Fader,
    Part::SceneB,
];

impl Part {
    fn id(self) -> Id {
        Id::unique(("performance", self))
    }
}

/// REPEAT's and ARP's rates, slow to fast: the name, the ticks between two
/// notes, and the master repeat's own number for it.
const RATES: [(&str, f64, f32); 6] = [
    ("1/4", PPQ, 3.0),
    ("1/8", PPQ / 2.0, 2.0),
    ("1/16", PPQ / 4.0, 1.0),
    ("1/16T", PPQ / 6.0, 4.0),
    ("1/32", PPQ / 8.0, 0.0),
    ("1/32T", PPQ / 12.0, 5.0),
];
/// The rate both start at.
const SIXTEENTH: usize = 2;
/// ARP's styles; the engine numbers them from 1. The master has no last
/// one, the order played: it goes at random there.
const STYLES: [&str; 5] = ["UP", "DOWN", "UP-DN", "RAND", "PLAYED"];
const MASTER_STYLES: usize = 4;
/// How far a drag on REPEAT or ARP goes for a step: this many times what
/// makes it a drag.
const STEP: f32 = 3.0;
/// The most the stick bends, in semitones, and crushes.
const BEND: f32 = 2.0;
const CRUSH: f32 = 0.85;

/// What the player holds live beside the song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Performance {
    /// Params held off the song's values, by block and param.
    pub params: BTreeMap<(BlockId, &'static str), f32>,
    /// What repeats the notes played on one instrument.
    pub repeat: Option<Repeat>,
}

/// An instrument's note repeat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeat {
    /// The instrument.
    pub block: BlockId,
    /// Ticks from a note to the next.
    pub ticks: f32,
    /// The arpeggio's style from 1, or 0 for every held note.
    pub pattern: u16,
}

/// What the stick moves: a voice, or the punch effects on the master.
#[derive(Clone, Copy)]
enum Stick {
    Voice(BlockId),
    Master(BlockId),
}

impl Stick {
    /// What it moves for `track`, if anything.
    fn of(project: &Project, track: &Track) -> Option<Self> {
        if !melodic(track) {
            return punch(project).map(Self::Master);
        }
        let voice = project.block_descriptor(track.target)?;
        voice.param_index("bend")?;
        Some(Self::Voice(track.target))
    }
}

/// What holds a key down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Finger(u64),
    Key(egui::Key),
    /// An assistive click, until the next one.
    Latch,
}

/// A finger on REPEAT, ARP or FILL.
struct Press {
    hold: u64,
    key: Key,
    from: Pos2,
    /// Whether it went sideways, once it is a drag, and its steps so far.
    across: Option<bool>,
    steps: i32,
}

/// The strip's own state.
pub struct State {
    held: Vec<(Key, Source)>,
    presses: Vec<Press>,
    /// The finger on the stick, and where it pushes it.
    push: Option<(u64, Vec2)>,
    /// The arrow keys that push it.
    arrows: Vec<egui::Key>,
    /// REPEAT's rate and ARP's, and ARP's style.
    rates: [usize; 2],
    style: usize,
    /// REPEAT or ARP, on for the selected track.
    on: Option<Key>,
    /// Whether the two keys hold the master now.
    master: bool,
    /// The tempo tapped on its knob.
    pub taps: Taps,
    sheet: Sheet,
    parts: Option<Parts>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            held: Vec::new(),
            presses: Vec::new(),
            push: None,
            arrows: Vec::new(),
            rates: [SIXTEENTH; 2],
            style: 0,
            on: None,
            master: false,
            taps: Taps::default(),
            sheet: Sheet(Pos2::ZERO),
            parts: None,
        }
    }
}

fn melodic(track: &Track) -> bool {
    matches!(track.kind, TrackKind::Melodic { .. })
}

/// The selected track.
fn selected(session: &Session) -> Option<&Track> {
    let seq = session.selection().track()?;
    session.project().tracks().iter().find(|t| t.seq == seq)
}

/// The punch effects on the master, if the song has them.
fn punch(project: &Project) -> Option<BlockId> {
    let on = |b: &&confu_song::Block| b.module == "confu.punch" && !b.bypass;
    project.topology().master.iter().find(on).map(|b| b.id)
}

/// What the key of the strip that `key` plays from the keyboard.
fn played(key: egui::Key) -> Option<Key> {
    match key {
        egui::Key::F => Some(Key::Fill),
        egui::Key::G => Some(Key::Repeat),
        egui::Key::H => Some(Key::Arp),
        _ => None,
    }
}

/// Where an arrow key points: right and up.
fn way(key: egui::Key) -> Option<Vec2> {
    match key {
        egui::Key::ArrowUp => Some(vec2(0.0, 1.0)),
        egui::Key::ArrowDown => Some(vec2(0.0, -1.0)),
        egui::Key::ArrowRight => Some(vec2(1.0, 0.0)),
        egui::Key::ArrowLeft => Some(vec2(-1.0, 0.0)),
        _ => None,
    }
}

impl State {
    /// What the strip does to the sound now.
    pub fn performance(&mut self, session: &Session) -> Performance {
        self.follow(session);
        let project = session.project();
        let mut live = Performance::default();
        if self.holds(Key::Fill) {
            let fill = |track: &Track| ((track.seq, "fill"), 1.0);
            live.params.extend(project.tracks().iter().map(fill));
        }
        let track = selected(session);
        let push = self.pushed();
        if push != Vec2::ZERO {
            let moves = match track.and_then(|track| Stick::of(project, track)) {
                Some(Stick::Voice(block)) => vec![
                    ((block, "bend"), push.y * BEND),
                    ((block, "vibrato"), push.x.abs()),
                ],
                Some(Stick::Master(block)) => vec![
                    ((block, "filter"), push.y),
                    ((block, "crush"), push.x.abs() * CRUSH),
                ],
                None => Vec::new(),
            };
            live.params.extend(moves);
        }
        let arp = self.holds(Key::Arp);
        if (arp || self.holds(Key::Repeat))
            && let Some(block) = punch(project)
        {
            // ARP's rate while both are held.
            let rate = RATES[self.rates[usize::from(arp)]].2;
            live.params.insert((block, "repeat"), 1.0);
            live.params.insert((block, "repeat_div"), rate);
            if arp {
                let style = (self.style + 1).min(MASTER_STYLES) as f32;
                live.params.insert((block, "arp"), style);
            }
        }
        live.repeat = self
            .on
            .zip(track)
            .filter(|(_, t)| melodic(t))
            .map(|(key, t)| {
                let arp = key == Key::Arp;
                Repeat {
                    block: t.target,
                    ticks: RATES[self.rates[usize::from(arp)]].1 as f32,
                    pattern: if arp { self.style as u16 + 1 } else { 0 },
                }
            });
        live
    }

    /// Lets go of everything held; what a finger or a key does until it
    /// lifts counts for nothing. A track's repeat stays on.
    pub fn release(&mut self) {
        self.held.clear();
        self.presses.clear();
        self.push = None;
        self.arrows.clear();
    }

    /// Takes the strip's keys from this frame's `events`: F, G and H, and
    /// with the focus on a part Enter, Space and the arrows. New presses
    /// count only while the strip `takes` them; a key let go always does.
    pub fn keys(
        &mut self,
        cx: &Cx,
        events: &mut Vec<Event>,
        (focused, takes): (Option<Id>, bool),
        out: &mut Vec<Action>,
    ) {
        self.follow(cx.session);
        let focused = ZONES.into_iter().find(|part| Some(part.id()) == focused);
        events.retain(|event| {
            let &Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
            } = event
            else {
                return true;
            };
            let key = physical_key.unwrap_or(key);
            if !pressed {
                self.arrows.retain(|&k| k != key);
                self.held.retain(|&(_, s)| s != Source::Key(key));
                return true;
            }
            if !takes || modifiers.any() {
                return true;
            }
            let part = match key {
                egui::Key::Enter | egui::Key::Space => focused,
                _ => played(key).map(Part::Key),
            };
            if let Some(Part::Key(part)) = part {
                if !repeat {
                    self.press(cx.session, part, Source::Key(key), out);
                }
                return false;
            }
            match (way(key), focused) {
                (Some(_), Some(Part::Stick)) => {
                    if !repeat {
                        self.arrows.push(key);
                    }
                }
                (Some(way), Some(Part::Key(part))) if part != Key::Fill => {
                    self.step(part, way.x != 0.0, (way.x + way.y) as i32, out);
                }
                _ => return true,
            }
            false
        });
    }

    /// Follows the transport: a change of what REPEAT and ARP do lets go
    /// of both, and drops the presses on them.
    fn follow(&mut self, session: &Session) {
        let transport = session.transport();
        let rolls = matches!(
            transport.state(),
            Transport::Playing | Transport::CountingIn
        );
        let master = rolls && !transport.armed();
        if core::mem::replace(&mut self.master, master) != master {
            self.on = None;
            self.held.retain(|h| h.0 == Key::Fill);
            self.presses.retain(|p| p.key == Key::Fill);
        }
    }

    fn holds(&self, key: Key) -> bool {
        self.held.iter().any(|h| h.0 == key)
    }

    /// Whether `key` is down, or on for the selected track: a drum has no
    /// notes to repeat, and it waits for a melodic one.
    fn down(&self, session: &Session, key: Key) -> bool {
        self.holds(key) || (self.on == Some(key) && selected(session).is_some_and(melodic))
    }

    /// Whether `key` does anything.
    fn plays(&self, project: &Project, key: Key) -> bool {
        key == Key::Fill || !self.master || punch(project).is_some()
    }

    /// Presses `key` from `source`: held until that lets go, or switched
    /// for the track.
    fn press(&mut self, session: &Session, key: Key, source: Source, out: &mut Vec<Action>) {
        if key != Key::Fill && !self.master {
            self.switch(session, key, out);
        } else if self.plays(session.project(), key) {
            self.held.push((key, source));
            if key != Key::Fill {
                out.push(Action::Say(self.name(key).to_uppercase()));
            }
        }
    }

    /// Switches REPEAT or ARP for the selected track: each turns the other
    /// off.
    fn switch(&mut self, session: &Session, key: Key, out: &mut Vec<Action>) {
        if !selected(session).is_some_and(melodic) {
            out.push(Action::Say(Text::MelodicOnly.name().to_owned()));
            return;
        }
        self.on = (self.on != Some(key)).then_some(key);
        let said = match self.on {
            Some(_) => self.name(key),
            None => text(key).with("off"),
        };
        out.push(Action::Say(said.to_uppercase()));
    }

    /// Steps the rate of REPEAT or ARP, or `across`, ARP's style.
    fn step(&mut self, key: Key, across: bool, by: i32, out: &mut Vec<Action>) {
        let arp = key == Key::Arp;
        if arp && across {
            self.style = (self.style as i32 + by).rem_euclid(STYLES.len() as i32) as usize;
        } else {
            let rate = &mut self.rates[usize::from(arp)];
            *rate = rate.saturating_add_signed(by as isize).min(RATES.len() - 1);
        }
        out.push(Action::Say(self.name(key).to_uppercase()));
    }

    /// What `key` is called: with its rate, and ARP its style.
    fn name(&self, key: Key) -> String {
        let [repeat, arp] = self.rates.map(|rate| RATES[rate].0);
        match key {
            Key::Fill => Text::Fill.name().to_owned(),
            Key::Repeat => Text::RepeatAt.with(repeat),
            Key::Arp => Text::ArpAt.with(format!("{} {arp}", STYLES[self.style])),
        }
    }

    /// Where the stick is pushed: right and up, within a circle of one.
    fn pushed(&self) -> Vec2 {
        match self.push {
            Some((_, push)) => push,
            None => {
                (self.arrows.iter().filter_map(|&k| way(k))).fold(Vec2::ZERO, |sum, way| sum + way)
            }
        }
    }
}

/// The text that names `key`.
fn text(key: Key) -> Text {
    match key {
        Key::Fill => Text::Fill,
        Key::Repeat => Text::RepeatAt,
        Key::Arp => Text::ArpAt,
    }
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        self.follow(cx.session);
        self.sheet = Sheet(rect.min);
        let parts = Parts::kept(self.parts.take(), ui.ctx(), draw::LIST, cx.tokens);
        let mut group = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .id_salt("performance")
                .accessibility_role(accesskit::Role::Group)
                .accessibility_label(Text::Performance.name()),
        );
        draw::base(&group, self.sheet, &parts);
        self.stick(cx, &mut group, &parts, asks);
        let song = cx.session.cue().song;
        for (part, dial) in [
            (Part::Tempo, Dial::Tempo(song)),
            (Part::Swing, Dial::Swing(song)),
        ] {
            self.knob(cx, &group, (part, dial), &parts, asks);
        }
        for key in [Key::Fill, Key::Repeat, Key::Arp] {
            self.key(cx, &mut group, key, &parts, asks);
        }
        self.waits(cx, &mut group, &parts, asks);
        self.parts = Some(parts);
    }

    fn owns(&self, owner: u64) -> bool {
        ZONES.iter().any(|part| part.id().value() == owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.push.is_some_and(|(h, _)| h == hold) || self.presses.iter().any(|p| p.hold == hold)
    }

    fn finger(&mut self, cx: &Cx, (finger, _): (Finger, f64), out: &mut Vec<Action>) {
        self.follow(cx.session);
        match finger {
            Finger::Down { hold, owner, at } => {
                match ZONES.into_iter().find(|part| part.id().value() == owner) {
                    // The newest finger has the stick.
                    Some(Part::Stick) => {
                        let track = selected(cx.session);
                        if track.is_some_and(|t| Stick::of(cx.session.project(), t).is_some()) {
                            self.push = Some((hold, self.sheet.push(at)));
                        }
                    }
                    Some(Part::Key(key)) => {
                        self.presses.push(Press {
                            hold,
                            key,
                            from: at,
                            across: None,
                            steps: 0,
                        });
                        // Off the master, only a tap switches it.
                        if key == Key::Fill || self.master {
                            self.press(cx.session, key, Source::Finger(hold), out);
                        }
                    }
                    _ => {}
                }
            }
            Finger::Move { hold, at } => {
                if let Some((_, push)) = self.push.as_mut().filter(|push| push.0 == hold) {
                    *push = self.sheet.push(at);
                    return;
                }
                let Some(press) = self.presses.iter_mut().find(|p| p.hold == hold) else {
                    return;
                };
                let gone = vec2(at.x - press.from.x, press.from.y - at.y);
                let wide = gone.x.abs() > gone.y.abs();
                if press.across.is_none() && gone.abs().max_elem() < cx.slop {
                    return;
                }
                // ARP's two ways go by how the drag began; REPEAT's are one.
                let began = *press.across.get_or_insert(wide);
                let across = if press.key == Key::Arp { began } else { wide };
                let travel = if across { gone.x } else { gone.y };
                let steps = (travel / (STEP * cx.slop)).round() as i32;
                let by = steps - core::mem::replace(&mut press.steps, steps);
                let key = press.key;
                if by != 0 && key != Key::Fill {
                    self.step(key, across, by, out);
                }
            }
            Finger::Up { hold } | Finger::Cancel { hold } => {
                self.push = self.push.filter(|push| push.0 != hold);
                self.held.retain(|h| h.1 != Source::Finger(hold));
                let Some(at) = self.presses.iter().position(|p| p.hold == hold) else {
                    return;
                };
                let press = self.presses.remove(at);
                let tap = press.across.is_none() && matches!(finger, Finger::Up { .. });
                if tap && press.key != Key::Fill && !self.master {
                    self.switch(cx.session, press.key, out);
                }
            }
        }
    }

    fn idle(&self) -> bool {
        self.push.is_none() && self.presses.is_empty()
    }
}

impl State {
    /// The stick, its two ways read out, and their names while it is pushed.
    fn stick(&self, cx: &Cx, ui: &mut Ui, parts: &Parts, asks: &mut Asks) {
        let at = (self.sheet, Part::Stick);
        let track = selected(cx.session);
        let on_drums = track.is_some_and(|t| !melodic(t));
        let enabled = track.is_some_and(|t| Stick::of(cx.session.project(), t).is_some());
        let push = if enabled { self.pushed() } else { Vec2::ZERO };
        let (name, up, across) = if on_drums {
            (Text::StickFilter, "FILTER", "CRUSH")
        } else {
            (Text::StickPitch, "PITCH", "VIBRATO")
        };
        let r = zone(ui, at, name, asks);
        let [x, y] = [push.x.abs(), push.y].map(|v| f64::from(v * 100.0).round());
        r.widget_info(|| WidgetInfo::slider(enabled, y, name.name()));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_value(format!("{up} {y}%, {across} {x}%"));
        });
        draw::stick(ui, self.sheet, push, enabled, parts);
        if self.push.is_some() || push != Vec2::ZERO || r.has_focus() {
            draw::legend(ui, at, Side::Left, up, parts);
            draw::legend(ui, at, Side::Under, across, parts);
        }
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }

    /// A knob on the song, up and down; a tap on the tempo's counts.
    fn knob(&self, cx: &Cx, ui: &Ui, (part, dial): (Part, Dial), parts: &Parts, asks: &mut Asks) {
        let project = cx.session.project();
        let at = (self.sheet, part);
        let (rect, _) = self.sheet.place(part);
        let target = Target::Song(dial);
        let sense = Sense::drag() | Sense::focusable_noninteractive();
        let r = view::tip(ui.interact(rect, part.id(), sense), dial.name());
        let (value, travel) = (target.value(project), target.travel(project));
        r.widget_info(|| WidgetInfo::slider(true, value, dial.name().name()));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_value(target.reads(project, value));
            if part == Part::Tempo {
                node.add_action(accesskit::Action::Click);
            }
        });
        view::steer(ui, &r, target, travel, Sideways::Rests, asks);
        if part == Part::Tempo {
            let taps = clicks(ui, &r);
            asks.actions
                .extend(core::iter::repeat_n(Action::TapTempo, taps));
        }
        asks.controls.push(Control {
            owner: r.id.value(),
            rect,
            policy: Policy::Newest,
            per_point: [0.0, -1.0 / f64::from(asks.turn.unwrap_or(pedal::TURN))],
            target,
            also: None,
            sideways: Sideways::Rests,
            layer: r.layer_id,
        });
        let held = r.is_pointer_button_down_on();
        draw::knob(ui, at, (travel as f32, held), (cx.tokens, parts));
        if held || r.has_focus() {
            let name = if part == Part::Tempo {
                "BPM · TAP"
            } else {
                "SWING"
            };
            draw::legend(ui, at, Side::Under, name, parts);
        }
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }

    /// FILL, REPEAT or ARP, sunk while it is down or on, and its rate and
    /// style beside it then.
    fn key(&mut self, cx: &Cx, ui: &mut Ui, key: Key, parts: &Parts, asks: &mut Asks) {
        let at = (self.sheet, Part::Key(key));
        let r = zone(ui, at, text(key), asks);
        let enabled = self.plays(cx.session.project(), key);
        let role = egui::Role::Button;
        let (on, name) = (self.down(cx.session, key), self.name(key));
        r.widget_info(|| WidgetInfo::selected(role, enabled, on, &name));
        if enabled {
            ui.ctx().accesskit_node_builder(r.id, |node| {
                node.add_action(accesskit::Action::Click);
            });
        }
        // An assistive click has no end: the next one lets go.
        for _ in 0..clicks(ui, &r) {
            if self.held.contains(&(key, Source::Latch)) {
                self.held.retain(|&h| h != (key, Source::Latch));
            } else {
                self.press(cx.session, key, Source::Latch, &mut asks.actions);
            }
        }
        let down = self.down(cx.session, key);
        draw::key(ui, at, (down, enabled), (cx.tokens, parts));
        let touched = self.presses.iter().any(|p| p.key == key);
        if key != Key::Fill && (down || touched || r.has_focus()) {
            let arp = key == Key::Arp;
            let rate = RATES[self.rates[usize::from(arp)]].0;
            draw::legend(ui, at, Side::Under, rate, parts);
            if arp {
                draw::legend(ui, at, Side::Over, STYLES[self.style], parts);
            }
        }
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }

    /// The keys that wait for what they work on: KEEP for recording, A, B
    /// and their fader for the scenes.
    fn waits(&self, cx: &Cx, ui: &mut Ui, parts: &Parts, asks: &mut Asks) {
        for (part, name) in [
            (Part::Keep, Text::KeepTake),
            (Part::SceneA, Text::SceneA),
            (Part::Fader, Text::MixerCrossfader),
            (Part::SceneB, Text::SceneB),
        ] {
            let (rect, _) = self.sheet.place(part);
            let r = view::tip(ui.interact(rect, part.id(), Sense::hover()), name);
            r.widget_info(|| match part {
                Part::Fader => WidgetInfo::slider(false, 0.0, name.name()),
                _ => WidgetInfo::labeled(egui::Role::Button, false, name.name()),
            });
            asks.zones.push((r.id.value(), rect));
            draw::key(ui, (self.sheet, part), (false, false), (cx.tokens, parts));
        }
    }
}

/// A part that takes fingers as a zone and the focus.
fn zone(ui: &Ui, (sheet, part): (Sheet, Part), tip: Text, asks: &mut Asks) -> Response {
    let (rect, _) = sheet.place(part);
    asks.zones.push((part.id().value(), rect));
    let r = ui.interact(rect, part.id(), Sense::focusable_noninteractive());
    view::tip(r, tip)
}

/// Assistive clicks on `r`, and presses of Enter or Space on it.
fn clicks(ui: &Ui, r: &Response) -> usize {
    let asked = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    let typed = if r.has_focus() {
        ui.input_mut(keys::presses)
    } else {
        0
    };
    asked + typed
}
