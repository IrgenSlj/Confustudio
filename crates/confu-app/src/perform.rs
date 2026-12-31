//! The performance strip over the pads (TOUCH.md): the stick, the tempo and
//! swing knobs, and the keys held to play. What they do is live: the engine
//! hears it beside the song ([`Performance`]) and the song never keeps it.
//!
//! FILL plays the steps set to it while it is held. REPEAT and ARP follow
//! the selection: with a track selected a tap switches them for the notes
//! played on it, and with a mix (the master, a group or a return) they are
//! held and play its Punch FX. A drag steps their rate, and sideways on ARP
//! its style. The stick pushes what the selected track sends its four ways
//! to ([`Track::pushed`]), or throws the selected mix into an effect
//! ([`Throw`]), and springs back. A tap in its middle opens what the ways
//! move, or the effects. A and B hold the scenes the fader goes between
//! ([`Scenes`]).

use std::collections::BTreeMap;

use confu_sdk::PPQ;
use confu_session::Session;
use confu_song::stick::Way;
use confu_song::{BlockId, Chain, End, FILL, Project, Track};
use confu_surface::Policy;
use confu_widgets::strings::Text;
use egui::accesskit;
use egui::{Event, Id, Pos2, Rect, Response, Sense, Ui, UiBuilder, Vec2, WidgetInfo, vec2};

use crate::action::Action;
use crate::action::Sheet as Over;
use crate::action::{Share, Throw};
use crate::asks;
use crate::asks::Asks;
use crate::chains;
use crate::control::{Control, Dial, Sideways, Swing, Target};
use crate::fittings::knob;
use crate::keys;
use crate::mode::{Cx, Finger, Mode};
use crate::parts::{List, Parts};

mod draw;
pub(crate) mod names;
pub(crate) use draw::LIST;
mod scenes;
mod share;
pub(crate) mod taps;
mod throw;

use draw::{Sheet, Side};
use names::Name;
use scenes::{Lifted, Scenes};
use share::Bars;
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
    Share,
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
    Part::Share,
    Part::SceneA,
    Part::Fader,
    Part::SceneB,
];

impl Part {
    fn id(self) -> Id {
        Id::unique(("performance", self))
    }

    /// The end of the fader it holds.
    fn end(self) -> Option<End> {
        match self {
            Part::SceneA => Some(End::A),
            Part::SceneB => Some(End::B),
            _ => None,
        }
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
/// A tap in the stick's middle: within this much of its reach, and lifted
/// this soon, in milliseconds.
const MIDDLE: f32 = 1.0 / 3.0;
const TAP_MS: f64 = 250.0;

/// What the player holds live beside the song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Performance {
    /// Params held off the song's values, by block and param.
    pub params: BTreeMap<(BlockId, &'static str), f32>,
    /// Params pushed on top of all that moves them, by how much of their
    /// range.
    pub pushes: BTreeMap<(BlockId, &'static str), f32>,
    /// Those of `params` a hand holds on a mix, which a take keeps; FILL is
    /// one on the mixer.
    pub held: BTreeMap<(BlockId, &'static str), f32>,
    /// Params the hand took over from their curves, which wait.
    pub hands: Vec<(BlockId, &'static str)>,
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

/// What the stick moves: a track's sound, or the punch effects on a mix.
#[derive(Clone, Copy)]
enum Stick<'a> {
    Track(&'a Track),
    Mix(BlockId),
}

/// A finger on the stick, and where it pushes it.
struct Thumb {
    hold: u64,
    push: Vec2,
    /// Where and when it came down, while it may be a tap in the middle.
    tap: Option<(Pos2, f64)>,
}

impl<'a> Stick<'a> {
    /// What it moves now, if anything.
    fn of(session: &'a Session) -> Option<Self> {
        match mix(session) {
            Some(chain) => punch(session.project(), chain).map(Self::Mix),
            None => selected(session).map(Self::Track),
        }
    }
}

/// The ways `push` goes, up or down and then sideways, each with how far:
/// up and right at rest.
fn ways(push: Vec2) -> [(Way, f32); 2] {
    let pick = |v: f32, less, more| (if v < 0.0 { less } else { more }, v.abs());
    [
        pick(push.y, Way::Down, Way::Up),
        pick(push.x, Way::Left, Way::Right),
    ]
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
    /// The finger on the stick.
    push: Option<Thumb>,
    /// The arrow keys that push it.
    arrows: Vec<egui::Key>,
    /// REPEAT's rate and ARP's, and ARP's style.
    rates: [usize; 2],
    style: usize,
    /// REPEAT or ARP, on for the selected track.
    on: Option<Key>,
    /// The mix the two keys hold; `None` while they switch a track.
    mix: Option<Chain>,
    /// What the stick throws each mix into; one left out filters.
    throws: Vec<(Chain, Throw)>,
    /// A, B and their fader.
    scenes: Scenes,
    /// SHARE and its length.
    bars: Bars,
    /// The tempo tapped on its knob.
    pub taps: Taps,
    /// The names of the stick, the tempo and the swing.
    names: [Name; 3],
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
            mix: None,
            throws: Vec::new(),
            scenes: Scenes::default(),
            bars: Bars::default(),
            taps: Taps::default(),
            names: [Name::default(); 3],
            sheet: Sheet(Pos2::ZERO),
            parts: None,
        }
    }
}

/// The selected track.
fn selected(session: &Session) -> Option<&Track> {
    let seq = session.selection().track()?;
    session.project().tracks().iter().find(|t| t.seq == seq)
}

/// The mix that is selected: the master, a group or a return.
fn mix(session: &Session) -> Option<Chain> {
    chains::current(session).filter(|chain| !matches!(chain, Chain::Voice(_)))
}

/// The punch effects on `chain`, if it has them.
pub(crate) fn punch(project: &Project, chain: Chain) -> Option<BlockId> {
    let on = |b: &&confu_song::Block| b.module == "confu.punch" && !b.bypass;
    (project.topology().chain(chain)?.iter().find(on)).map(|b| b.id)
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
        // Under all that is held: a fill or a throw wins over the fader.
        live.params.extend(self.scenes.values(project));
        if self.holds(Key::Fill) {
            let fill = |track: &Track| ((track.seq, "fill"), 1.0);
            live.params.extend(project.tracks().iter().map(fill));
            live.held.insert((project.topology().mixer, FILL), 1.0);
        }
        let push = self.pushed();
        if push != Vec2::ZERO {
            match Stick::of(session) {
                Some(Stick::Track(track)) => {
                    for (way, far) in ways(push) {
                        if let Some((param, amount)) = track.pushed(way) {
                            // Two ways may move one param.
                            *live.pushes.entry((track.target, param)).or_default() +=
                                far * amount as f32;
                        }
                    }
                }
                Some(Stick::Mix(block)) => {
                    let params = self.throw(session).params(push);
                    (live.held).extend(params.map(|(param, v)| ((block, param), v)));
                }
                None => {}
            }
        }
        let arp = self.holds(Key::Arp);
        if (arp || self.holds(Key::Repeat))
            && let Some(block) = self.mix.and_then(|chain| punch(project, chain))
        {
            // ARP's rate while both are held.
            let rate = RATES[self.rates[usize::from(arp)]].2;
            live.held.insert((block, "repeat"), 1.0);
            live.held.insert((block, "repeat_div"), rate);
            if arp {
                let style = (self.style + 1).min(MASTER_STYLES) as f32;
                live.held.insert((block, "arp"), style);
            }
        }
        let on_mix = live.held.iter().filter(|((_, id), _)| *id != FILL);
        live.params.extend(on_mix.map(|(&at, &v)| (at, v)));
        live.repeat = (self.on.filter(|_| self.mix.is_none()))
            .zip(selected(session))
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
        self.scenes.release();
        self.bars.release();
    }

    /// The end held, and the scene on it.
    pub fn scene(&self, project: &Project) -> Option<(End, usize)> {
        let end = self.scenes.end()?;
        Some((end, project.ends()[end.index()]))
    }

    /// The scene held was put to use, so the hold is no tap.
    pub fn used(&mut self) {
        self.scenes.used();
    }

    /// Mutes the scenes, or lets them play again; what says which.
    pub fn mute_scenes(&mut self) -> &'static str {
        let muted = self.scenes.mute();
        [Text::ScenesPlay, Text::ScenesMuted][usize::from(muted)].name()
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
            match part {
                Some(Part::Key(part)) => {
                    if !repeat {
                        self.press(cx.session, part, Source::Key(key), out);
                    }
                    return false;
                }
                Some(Part::Share) => {
                    if !repeat {
                        out.push(self.bars.tap(cx.share));
                    }
                    return false;
                }
                Some(part) if part.end().is_some() || part == Part::Fader => {
                    match part.end() {
                        _ if repeat => {}
                        Some(end) => self.scenes.latch(end),
                        None => out.push(Action::MuteScenes),
                    }
                    return false;
                }
                _ => {}
            }
            if focused == Some(Part::Fader) && self.slides(key) {
                return false;
            }
            match (way(key), focused) {
                (Some(_), Some(Part::Stick)) => {
                    if !repeat {
                        self.arrows.push(key);
                    }
                }
                (Some(way), Some(Part::Share)) => {
                    out.push(self.bars.step([way.y as i32, way.x as i32]));
                }
                (Some(way), Some(Part::Key(part))) if part != Key::Fill => {
                    self.step(part, way.x != 0.0, (way.x + way.y) as i32, out);
                }
                _ => return true,
            }
            false
        });
    }

    /// Moves the focused fader as `key` asks; whether it asks anything.
    fn slides(&mut self, key: egui::Key) -> bool {
        match (key, way(key)) {
            (egui::Key::Home, _) => self.scenes.set(0.0),
            (egui::Key::End, _) => self.scenes.set(1.0),
            (egui::Key::PageUp, _) => self.scenes.step(10.0),
            (egui::Key::PageDown, _) => self.scenes.step(-10.0),
            (_, Some(way)) => self.scenes.step(way.x + way.y),
            _ => return false,
        }
        true
    }

    /// Follows the selection: another mix, or a track, lets go of REPEAT
    /// and ARP and drops the presses on them. One on for the track waits
    /// while a mix is selected.
    fn follow(&mut self, session: &Session) {
        let mix = mix(session);
        if core::mem::replace(&mut self.mix, mix) != mix {
            self.held.retain(|h| h.0 == Key::Fill);
            self.presses.retain(|p| p.key == Key::Fill);
        }
    }

    /// What the stick throws the selected mix into.
    fn throw(&self, session: &Session) -> Throw {
        let mix = mix(session);
        (self.throws.iter())
            .find(|t| Some(t.0) == mix)
            .map_or(Throw::default(), |t| t.1)
    }

    /// Throws `mix` into `throw` from now on.
    pub fn pick(&mut self, mix: Chain, throw: Throw) {
        self.throws.retain(|t| t.0 != mix);
        self.throws.push((mix, throw));
    }

    /// Opens what the stick's ways move on the selected track, or the
    /// effects it throws the selected mix into.
    fn opens(&self, session: &Session) -> Option<Action> {
        let sheet = match Stick::of(session)? {
            Stick::Track(track) => Over::Stick {
                track: track.seq,
                way: None,
            },
            Stick::Mix(_) => Over::Throw {
                mix: mix(session)?,
                now: self.throw(session),
            },
        };
        Some(Action::Sheet(Some(sheet)))
    }

    fn holds(&self, key: Key) -> bool {
        self.held.iter().any(|h| h.0 == key)
    }

    /// Whether `key` is down, or on for the selected track.
    fn down(&self, key: Key) -> bool {
        self.holds(key) || (self.on == Some(key) && self.mix.is_none())
    }

    /// Whether `key` does anything.
    fn plays(&self, project: &Project, key: Key) -> bool {
        key == Key::Fill || self.mix.is_none_or(|chain| punch(project, chain).is_some())
    }

    /// Presses `key` from `source`: held until that lets go, or switched
    /// for the track.
    fn press(&mut self, session: &Session, key: Key, source: Source, out: &mut Vec<Action>) {
        if !self.plays(session.project(), key) {
            out.push(Action::Say(Text::NeedsPunch.name().to_owned()));
        } else if key != Key::Fill && self.mix.is_none() {
            self.switch(key, out);
        } else {
            self.held.push((key, source));
            if key != Key::Fill {
                out.push(Action::Say(self.name(key).to_uppercase()));
            }
        }
    }

    /// Switches REPEAT or ARP for the selected track: each turns the other
    /// off.
    fn switch(&mut self, key: Key, out: &mut Vec<Action>) {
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
        match &self.push {
            Some(thumb) => thumb.push,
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
        let mut parts = Parts::kept(
            self.parts.take(),
            ui.ctx(),
            List::Strip,
            (cx.tokens, cx.look),
        );
        let mut group = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .id_salt("performance")
                .accessibility_role(accesskit::Role::Group)
                .accessibility_label(Text::Performance.name()),
        );
        draw::base(&group, self.sheet, &parts);
        self.stick(cx, &mut group, &mut parts, asks);
        let song = cx.session.cue().song;
        for (part, dial) in [
            (Part::Tempo, Dial::Tempo(song)),
            (Part::Swing, Dial::Swing(Swing::in_hand(cx.session))),
        ] {
            self.knob(cx, &mut group, (part, dial), &mut parts, asks);
        }
        for key in [Key::Fill, Key::Repeat, Key::Arp] {
            self.key(cx, &mut group, key, &parts, asks);
        }
        self.share(cx, &mut group, &mut parts, asks);
        for part in [Part::SceneA, Part::Fader, Part::SceneB] {
            self.scene_part(cx, &mut group, part, &parts, asks);
        }
        self.parts = Some(parts);
    }

    fn owns(&self, owner: u64) -> bool {
        ZONES.iter().any(|part| part.id().value() == owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.push.as_ref().is_some_and(|thumb| thumb.hold == hold)
            || self.presses.iter().any(|p| p.hold == hold)
            || self.scenes.has(hold)
            || self.bars.has(Some(hold))
    }

    fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        self.follow(cx.session);
        match finger {
            Finger::Down { hold, owner, at } => {
                match ZONES.into_iter().find(|part| part.id().value() == owner) {
                    // The newest finger has the stick.
                    Some(Part::Stick) if Stick::of(cx.session).is_some() => {
                        let push = self.sheet.push(at);
                        self.push = Some(Thumb {
                            hold,
                            push,
                            tap: (push.length() < MIDDLE).then_some((at, now_ms)),
                        });
                    }
                    Some(Part::Key(key)) => {
                        self.presses.push(Press {
                            hold,
                            key,
                            from: at,
                            across: None,
                            steps: 0,
                        });
                        // On a track, only a tap switches it.
                        if key == Key::Fill || self.mix.is_some() {
                            self.press(cx.session, key, Source::Finger(hold), out);
                        }
                    }
                    Some(Part::Share) => self.bars.down(hold, at),
                    Some(Part::Fader) => {
                        let cap = at.x - self.sheet.cap(self.scenes.x()).center().x;
                        self.scenes.grab(hold, (at.x, cap), now_ms);
                    }
                    Some(part) => {
                        if let Some(end) = part.end() {
                            self.scenes.press(hold, end, now_ms);
                        }
                    }
                    None => {}
                }
            }
            Finger::Move { hold, at } => {
                self.scenes.moved(hold, at.x, cx.slop);
                out.extend(self.bars.moved(hold, at, cx.slop, cx.share));
                if let Some(thumb) = self.push.as_mut().filter(|t| t.hold == hold) {
                    thumb.push = self.sheet.push(at);
                    thumb.tap = thumb
                        .tap
                        .filter(|(from, _)| (at - *from).length() < cx.slop);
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
                let called_off = matches!(finger, Finger::Cancel { .. });
                out.extend(self.bars.lift(hold, called_off, cx.share));
                if self.scenes.lift(hold, called_off, now_ms) == Lifted::Mute {
                    out.push(Action::MuteScenes);
                }
                if let Some(thumb) = self.push.take_if(|t| t.hold == hold) {
                    let tap = matches!(finger, Finger::Up { .. })
                        && thumb.tap.is_some_and(|(_, from)| now_ms - from <= TAP_MS);
                    out.extend(tap.then(|| self.opens(cx.session)).flatten());
                }
                self.held.retain(|h| h.1 != Source::Finger(hold));
                let Some(at) = self.presses.iter().position(|p| p.hold == hold) else {
                    return;
                };
                let press = self.presses.remove(at);
                let tap = press.across.is_none() && matches!(finger, Finger::Up { .. });
                if tap && press.key != Key::Fill && self.mix.is_none() {
                    self.switch(press.key, out);
                }
            }
        }
    }

    fn idle(&self) -> bool {
        self.push.is_none() && self.presses.is_empty() && self.scenes.idle() && !self.bars.has(None)
    }
}

impl State {
    /// The stick, what it moves read out, and named while it is pushed.
    fn stick(&mut self, cx: &Cx, ui: &mut Ui, parts: &mut Parts, asks: &mut Asks) {
        let at = (self.sheet, Part::Stick);
        let moves = Stick::of(cx.session);
        let enabled = moves.is_some();
        let push = if enabled { self.pushed() } else { Vec2::ZERO };
        let (name, names) = match moves {
            Some(Stick::Mix(_)) => (Text::StickMix, self.throw(cx.session).axes().map(Some)),
            Some(Stick::Track(track)) => {
                let named = |(way, _)| {
                    let (id, _) = track.pushed(way)?;
                    let descriptor = track.target_descriptor();
                    Some(descriptor.params[descriptor.param_index(id)?].name)
                };
                (Text::StickTrack, ways(push).map(named))
            }
            None => (Text::StickTrack, [None; 2]),
        };
        let r = zone(ui, at, name, asks);
        let at_axes = match moves {
            Some(Stick::Mix(_)) => self.throw(cx.session).reads(push),
            _ => vec2(push.x.abs(), push.y),
        };
        let [y, x] = [at_axes.y, at_axes.x].map(|v| f64::from(v * 100.0).round());
        r.widget_info(|| WidgetInfo::slider(enabled, y, name.name()));
        let reads = names.into_iter().zip([y, x]);
        let reads: Vec<String> = reads
            .filter_map(|(name, v)| Some(format!("{} {v}%", name?)))
            .collect();
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_value(reads.join(", "));
            if enabled {
                node.add_action(accesskit::Action::Click);
            }
        });
        if clicks(ui, &r) > 0 {
            asks.actions.extend(self.opens(cx.session));
        }
        draw::stick(ui, self.sheet, push, enabled, parts);
        let touched = self.push.is_some() || push != Vec2::ZERO || r.has_focus();
        let shows = self.names[0].show(ui, touched);
        let sides = [("PITCH", Side::Left), ("VIBRATO", Side::Under)];
        for ((part, side), name) in sides.into_iter().zip(names) {
            if let Some(name) = name {
                parts.reword(ui.ctx(), part, &draw::one_word(name).to_uppercase());
                draw::legend(ui, at, side, (part, shows), parts);
            }
        }
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }

    /// A knob on the song or what is in hand, up and down; a tap on the tempo's counts.
    fn knob(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        (part, dial): (Part, Dial),
        parts: &mut Parts,
        asks: &mut Asks,
    ) {
        let project = cx.session.project();
        let at = (self.sheet, part);
        let (rect, _) = self.sheet.place(part);
        let target = Target::Song(dial);
        let sense = Sense::drag() | Sense::focusable_noninteractive();
        let r = asks::tip(ui.interact(rect, part.id(), sense), dial.name());
        let (value, travel) = (target.value(project), target.travel(project));
        r.widget_info(|| WidgetInfo::slider(true, value, dial.name().name()));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_value(target.reads(project, value));
            if part == Part::Tempo {
                node.add_action(accesskit::Action::Click);
            }
        });
        asks::steer(ui, &r, target, travel, Sideways::Rests, asks);
        if part == Part::Tempo {
            let taps = clicks(ui, &r);
            asks.actions
                .extend(core::iter::repeat_n(Action::TapTempo, taps));
        }
        asks.controls.push(Control {
            owner: r.id.value(),
            rect,
            policy: Policy::Newest,
            per_point: [0.0, -1.0 / f64::from(asks.turn.unwrap_or(knob::TURN))],
            target,
            also: None,
            sideways: Sideways::Rests,
            // Taps on the tempo count its beat.
            resets: part != Part::Tempo,
            layer: r.layer_id,
        });
        let held = r.is_pointer_button_down_on();
        draw::knob(ui, at, (travel as f32, held), parts);
        let (part, name, says) = if part == Part::Tempo {
            ("BPM · TAP", 1, format!("BPM {value:.0}"))
        } else {
            ("SWING", 2, format!("SWING {:.0}%", value * 100.0))
        };
        let name = &mut self.names[name];
        let turned = name.turned(ui, travel as f32);
        let shows = name.show(ui, held || turned || r.has_focus());
        if shows > 0.0 {
            parts.reword(ui.ctx(), part, &says);
            draw::legend(ui, at, Side::Under, (part, shows), parts);
        }
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }

    /// FILL, REPEAT or ARP, sunk while it is down or on, with its rate and
    /// style on it.
    fn key(&mut self, cx: &Cx, ui: &mut Ui, key: Key, parts: &Parts, asks: &mut Asks) {
        let at = (self.sheet, Part::Key(key));
        let r = zone(ui, at, text(key), asks);
        let enabled = self.plays(cx.session.project(), key);
        let role = egui::Role::Button;
        let (on, name) = (self.down(key), self.name(key));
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
        let down = self.down(key);
        draw::key(ui, at, (down, enabled), (cx.tokens, parts));
        if key != Key::Fill {
            let arp = key == Key::Arp;
            let rate = RATES[self.rates[usize::from(arp)]].0;
            draw::small(ui, at, Side::Under, (rate, down), parts);
            if arp {
                draw::small(ui, at, Side::Over, (STYLES[self.style], down), parts);
            }
        }
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }

    /// A tap on SHARE, on any product.
    pub(crate) fn tap_share(&mut self, share: Share) -> Action {
        self.bars.tap(share)
    }

    /// SHARE, with its length or how far its take is under it.
    fn share(&mut self, cx: &Cx, ui: &mut Ui, parts: &mut Parts, asks: &mut Asks) {
        let at = (self.sheet, Part::Share);
        let r = zone(ui, at, Text::ShareTake, asks);
        let (on, name) = (cx.share.under_way(), self.bars.name(cx.share));
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, &name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.add_action(accesskit::Action::Click);
        });
        for _ in 0..clicks(ui, &r) {
            asks.actions.push(self.bars.tap(cx.share));
        }
        draw::key(ui, at, (on, true), (cx.tokens, parts));
        let legend = self.bars.legend(cx.share).to_uppercase();
        for part in ["4 BARS", "4 BARS on"] {
            parts.reword(ui.ctx(), part, &legend);
        }
        draw::small(ui, at, Side::Under, ("4 BARS", on), parts);
        if r.has_focus() {
            draw::focus(ui, at, cx.tokens);
        }
    }
}

/// Whether the part with this owner is held while other fingers play.
pub fn holds(owner: u64) -> bool {
    [Part::SceneA, Part::SceneB, Part::Key(Key::Fill)]
        .iter()
        .any(|part| part.id().value() == owner)
}

/// A part that takes fingers as a zone and the focus.
fn zone(ui: &Ui, (sheet, part): (Sheet, Part), tip: Text, asks: &mut Asks) -> Response {
    let rect = sheet.reach(part);
    asks.zones.push((part.id().value(), rect));
    let r = ui.interact(rect, part.id(), Sense::focusable_noninteractive());
    asks::tip(r, tip)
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
