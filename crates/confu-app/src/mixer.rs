//! The mixer in the middle (D1, D2): nine strips on the track keys' rail,
//! each above its track's key, with the master fixed over the last place
//! and the returns, while they are open, before it.
//!
//! A strip is a mixer channel. Tracks that play one instrument share its
//! channel, so they share one strip as wide as their keys: the kit. One
//! that stands apart from the others shows where its strip is. A group has a
//! strip of its own before its tracks', and a frame round them all.
//!
//! A finger that goes sideways anywhere on the strips slides the rail,
//! and moves nothing else; a fader or a knob goes up and down. The mute
//! and solo keys are live, never an edit. Every finger is its own (TOUCH).

pub mod draw;
mod fixed;
mod group;
pub mod meters;
mod pages;

use core::ops::Range;

use confu_modules::mixer::EqSettings;
use confu_session::{Select, Session};
use confu_song::{BlockId, Chain, Project, Slot, Track, TrackKind};
use confu_surface::Policy;
use confu_widgets::strings::Text;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::{Context, Id, Rect, Sense, Ui, UiBuilder, WidgetInfo, accesskit, pos2, vec2};

use crate::action::Action;
use crate::asks;
use crate::asks::Asks;
use crate::control::{Control, Param, Sideways, Target};
use crate::curved::Curves;
use crate::fittings::knob;
use crate::mode::{Cx, Finger, Mode};
use crate::parts::{List, Parts};
use crate::strip::{Pin, Place, Rail, SPACE, VISIBLE, bezel, frame, pinned, places};
use crate::{chains, clear, keys};
use draw::{Dial, Under};
use meters::{Meters, Source};
use pages::Page;

/// Where a strip's controls part, in points from its top: a finger takes
/// each over the strip's whole width, whatever is drawn there. The last,
/// the fader, goes on to the strip's foot.
const NAME: f32 = 75.0;
const PAN: f32 = 162.0;
const MUTE: f32 = 210.0;
const SOLO: f32 = 258.0;

/// The mixer's fingers and what it last drew: never saved.
#[derive(Default)]
pub struct State {
    /// How far the rail of track keys is scrolled, in points: the strips
    /// go with it.
    pub scroll: f32,
    /// Whether the returns' strips show before the master's.
    pub open: bool,
    /// Whether tracks are picked for a group, whose key takes a place.
    pub picked: bool,
    /// The groups whose tracks' strips are folded away.
    pub folded: Vec<BlockId>,
    /// What the strips' lights show.
    pub meters: Meters,
    /// The fader to take the focus, asked for once the strips are drawn:
    /// egui lets go of a focus as it sees the click that asked for it.
    pub focus: Option<Id>,
    /// The keys and name screens last drawn, by their zones' owners, and
    /// what a tap on each asks for.
    zones: Vec<(u64, Vec<Action>)>,
    presses: Vec<Press>,
    parts: Option<Parts>,
    /// What every channel shows under its keys.
    page: Page,
    /// What was selected as Delete asked whether it should go: another
    /// selection takes the question back.
    asking: Option<Selected>,
}

/// The track and the block selected.
type Selected = (Option<BlockId>, Option<BlockId>);

impl State {
    /// What Delete is asking about, if it is.
    pub fn asked(&self, session: &Session) -> Option<crate::action::Target> {
        self.asking.filter(|&was| was == selected(session))?;
        clear::target(session)
    }

    /// Asks whether what is selected should go: whether anything can.
    pub fn ask(&mut self, session: &Session) -> bool {
        self.asking = clear::target(session).map(|_| selected(session));
        self.asking.is_some()
    }

    /// Takes the question back: whether there was one.
    pub fn unask(&mut self) -> bool {
        self.asking.take().is_some()
    }

    /// Lays the parts out before the mixer first opens.
    pub fn prepare(&mut self, ctx: &Context, look: (&Tokens, u64)) {
        if self.parts.is_none() {
            self.parts = Some(Parts::kept(None, ctx, List::Mixer, look));
        }
    }

    /// Turns every channel to its next page.
    pub fn turn(&mut self) {
        self.page = self.page.next();
    }
}

fn selected(session: &Session) -> Selected {
    let selection = session.selection();
    (selection.track(), selection.block())
}

/// A finger on a key or a name screen.
struct Press {
    hold: u64,
    owner: u64,
    /// Where it landed, and where it is, across.
    from: f32,
    x: f32,
    /// Whether it went sideways: it slides the rail, and is no tap.
    slid: bool,
}

/// A strip and the places it takes on the rail.
struct Strip<'a> {
    kind: Kind<'a>,
    places: Range<usize>,
}

impl Strip<'_> {
    /// Whether it is a mix's black one: the master's or a group's.
    fn dark(&self) -> bool {
        matches!(self.kind, Kind::Master | Kind::Group(_))
    }
}

enum Kind<'a> {
    /// A mixer channel, its number and the tracks that play through it.
    Channel(usize, usize, Vec<&'a Track>),
    /// A track apart from the others on its channel, its number, and the
    /// number of the strip they share.
    Apart(&'a Track, usize, usize),
    /// A group, by its strip.
    Group(BlockId),
    /// The place under which a key groups the picked tracks.
    Bare,
    /// A return, by its send.
    Return(usize),
    Master,
}

/// A strip's own params, its name, and what tells its keys from others'.
struct Lane<'a> {
    block: BlockId,
    prefix: String,
    name: &'a str,
    key: BlockId,
}

impl<'a> Lane<'a> {
    /// The mixer channel of the tracks called `name`, `key` one of them.
    fn channel(channel: usize, name: &'a str, key: BlockId) -> Self {
        Self {
            block: Slot::MIXER,
            prefix: format!("ch{}_", channel + 1),
            name,
            key,
        }
    }

    fn param(&self, project: &Project, what: &str) -> Option<Param> {
        Param::of(project, self.block, &format!("{}{what}", self.prefix))
    }
}

/// The strips above the keys in `places`.
fn channels<'a>(project: &'a Project, places: &[Place]) -> Vec<Strip<'a>> {
    let tracks = project.tracks();
    let mut strips = Vec::new();
    let mut at = 0;
    while let Some(&place) = places.get(at) {
        let Place::Track(_, index) = place else {
            strips.push(Strip {
                kind: Kind::Group(place.id()),
                places: at..at + 1,
            });
            at += 1;
            continue;
        };
        let track = &tracks[index];
        let shares = |t: &&Track| t.target == track.target;
        let first = tracks.iter().take_while(|t| !shares(t)).count();
        let Some(voice) = project.topology().voice(track.target) else {
            at += 1;
            continue;
        };
        let (kind, end) = if first == index {
            let run = tracks[index..].iter().take_while(shares).count();
            let all = tracks.iter().filter(shares).collect();
            (Kind::Channel(voice.channel, index + 1, all), at + run)
        } else {
            (Kind::Apart(track, index + 1, first + 1), at + 1)
        };
        strips.push(Strip {
            kind,
            places: at..end,
        });
        at = end;
    }
    strips
}

/// The strips fixed over the rail's last places, above their keys.
fn fixed(project: &Project, open: bool, picked: bool) -> Vec<Strip<'_>> {
    let pins = pinned(project, open, picked);
    let first = VISIBLE - pins.len();
    (pins.into_iter().zip(first..))
        .map(|(pin, at)| Strip {
            kind: match pin {
                Pin::Gather => Kind::Bare,
                Pin::Return(send) => Kind::Return(send),
                Pin::Master => Kind::Master,
            },
            places: at..at + 1,
        })
        .collect()
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let rail = Rail {
            pinned: pinned(project, self.open, self.picked).len(),
            ..Rail::of(rect)
        };
        let parts = Parts::kept(
            self.parts.take(),
            ui.ctx(),
            List::Mixer,
            (cx.tokens, cx.look),
        );
        draw::well(ui.painter(), rect, cx.tokens);
        let mut desk = Desk {
            cx,
            rail,
            scroll: Some(self.scroll),
            parts: &parts,
            presses: &self.presses,
            meters: &self.meters,
            now: ui.input(|i| i.modifiers.shift),
            page: self.page,
            asked: self.asked(cx.session),
            zones: Vec::new(),
        };
        // The tracks' strips scroll under the fixed ones.
        let first = rail.key(VISIBLE - rail.pinned, 0.0).left();
        let room = Rect::from_min_max(
            pos2(rail.view.left() - SPACE / 2.0, rect.top()),
            pos2(first - SPACE / 2.0, rect.bottom()),
        );
        let mut under = ui.new_child(UiBuilder::new().max_rect(room));
        under.set_clip_rect(room.intersect(ui.clip_rect()));
        let places = places::places(project, &self.folded);
        for (_, span) in places::spans(project, &places) {
            let key = |at| rail.key(at, self.scroll);
            let held = key(span.start).union(key(span.end - 1));
            frame(&under, (rect, rail.tracks()), held, draw::KEY, cx.tokens);
        }
        for strip in channels(project, &places) {
            desk.strip(&under, &strip, asks);
        }
        desk.scroll = None;
        let fixed = fixed(project, self.open, self.picked);
        if let [first, .., last] = &fixed[..] {
            let [first, last] = [first, last].map(|s| rail.key(s.places.start, 0.0));
            let held = (first.union(last), draw::KEY);
            bezel(ui, rect, held, draw::WELL, cx.tokens);
        }
        for strip in fixed {
            desk.strip(ui, &strip, asks);
        }
        self.zones = desk.zones;
        self.parts = Some(parts);
        if let Some(fader) = self.focus.take() {
            ui.memory_mut(|m| m.request_focus(fader));
        }
    }

    fn owns(&self, owner: u64) -> bool {
        self.zones.iter().any(|(o, _)| *o == owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.presses.iter().any(|p| p.hold == hold)
    }

    fn finger(&mut self, cx: &Cx, (finger, _): (Finger, f64), out: &mut Vec<Action>) {
        match finger {
            Finger::Down { hold, owner, at } => self.presses.push(Press {
                hold,
                owner,
                from: at.x,
                x: at.x,
                slid: false,
            }),
            Finger::Move { hold, at } => {
                let Some(press) = self.presses.iter_mut().find(|p| p.hold == hold) else {
                    return;
                };
                if !press.slid && (at.x - press.from).abs() < cx.slop {
                    return;
                }
                out.push(Action::Slide(press.x - at.x));
                press.slid = true;
                press.x = at.x;
            }
            Finger::Up { hold } => {
                let Some(at) = self.presses.iter().position(|p| p.hold == hold) else {
                    return;
                };
                let press = self.presses.swap_remove(at);
                let zone = self.zones.iter().find(|(owner, _)| *owner == press.owner);
                if let Some((_, actions)) = zone.filter(|_| !press.slid) {
                    out.extend(actions.iter().cloned());
                }
            }
            Finger::Cancel { hold } => self.presses.retain(|p| p.hold != hold),
        }
    }

    fn idle(&self) -> bool {
        self.presses.is_empty()
    }
}

/// What the strips read and gather while they draw.
struct Desk<'a> {
    cx: &'a Cx<'a>,
    rail: Rail,
    /// The rail's scroll, or `None` for the strips that stay.
    scroll: Option<f32>,
    parts: &'a Parts,
    presses: &'a [Press],
    meters: &'a Meters,
    /// Whether a mute acts at once.
    now: bool,
    page: Page,
    /// What Delete asks about.
    asked: Option<crate::action::Target>,
    zones: Vec<(u64, Vec<Action>)>,
}

/// A key or a name screen, for keys and assistive tools.
struct Key {
    id: Id,
    name: String,
    tip: Option<Text>,
    /// Whether it is on, or its strip the current track's; `None` for one
    /// that is never on.
    on: Option<bool>,
}

/// A knob on a strip.
struct Knob<'a> {
    param: Param,
    tip: Option<Text>,
    /// What a screen reader calls it.
    name: &'a str,
    /// The word under it.
    caption: &'a str,
    /// Whether it stands in a column with no room for two lines: its value
    /// takes its name's place while the knob is in use.
    close: bool,
}

impl Desk<'_> {
    fn strip(&mut self, ui: &Ui, strip: &Strip<'_>, asks: &mut Asks) {
        let (rail, scroll) = (self.rail, self.scroll.unwrap_or(0.0));
        let rect = rail
            .key(strip.places.start, scroll)
            .union(rail.key(strip.places.end - 1, scroll));
        let seen = rect.expand(SPACE / 2.0).intersects(ui.clip_rect());
        let project = self.cx.session.project();
        let sheet = draw::Sheet::of(rect);
        match &strip.kind {
            Kind::Channel(channel, number, tracks) => {
                let name = match tracks[..] {
                    [track] => track.name.as_str(),
                    _ => Text::Kit.name(),
                };
                let current = self.current(tracks);
                let light = (current.or(tracks.first().copied())).map(|t| match t.kind {
                    // Drums that share a channel share the drums' own green.
                    TrackKind::Drum { .. } if t.colour.is_none() && tracks.len() > 1 => {
                        self.cx.tokens.colours.track_drums_led
                    }
                    _ => crate::seq::light(t, self.cx.tokens)[1],
                });
                let ring = light.filter(|_| self.held(tracks));
                if seen {
                    draw::body(ui.painter(), rect, ring, self.cx.tokens);
                    let under = Under::Eq(eq(project, *channel, self.cx.scene, &asks.curves));
                    let number = format!("{number:02}");
                    draw::screen(ui.painter(), &sheet, (&number, under), self.cx.tokens);
                }
                self.select(ui, (strip, rect), (name, tracks), asks);
                let lane = Lane::channel(*channel, name, tracks[0].seq);
                if let Some(param) = lane.param(project, "pan") {
                    let pan = Knob {
                        param,
                        tip: Some(Text::Pan),
                        name: &Text::PanOf.with(name),
                        caption: Text::Pan.name(),
                        close: false,
                    };
                    let place = (sheet.knob(false), (NAME, PAN));
                    self.knob(ui, (strip, rect), place, pan, asks);
                }
                self.silence(ui, (strip, rect), (&lane, tracks), asks);
                if self.page != Page::Fader {
                    self.knobs(ui, (strip, rect), &lane, asks);
                } else if let Some(gain) = lane.param(project, "gain") {
                    let from = Source::Channel(Slot::MIXER, *channel as u8);
                    let lights = (from, light.unwrap_or(self.cx.tokens.colours.led));
                    self.fader(ui, (strip, rect), (gain, name), lights, asks);
                }
            }
            Kind::Apart(track, number, with) => {
                if seen {
                    let tracks = core::slice::from_ref(track);
                    let light = crate::seq::light(track, self.cx.tokens)[1];
                    let ring = self.held(tracks).then_some(light);
                    draw::body(ui.painter(), rect, ring, self.cx.tokens);
                    let with = format!("{} {with:02}", Text::Kit.name());
                    let words = (&*format!("{number:02}"), Under::Words(&with));
                    draw::screen(ui.painter(), &sheet, words, self.cx.tokens);
                }
                self.select(ui, (strip, rect), (&track.name, &[track]), asks);
            }
            Kind::Group(group) => self.group(ui, (strip, rect), *group, asks),
            Kind::Bare => {}
            Kind::Return(send) => self.back(ui, (strip, rect), *send, asks),
            Kind::Master => self.main(ui, (strip, rect), asks),
        }
    }

    /// The current track, if it is one of `tracks`.
    fn current<'t>(&self, tracks: &[&'t Track]) -> Option<&'t Track> {
        let current = self.cx.session.selection().track()?;
        tracks.iter().find(|t| t.seq == current).copied()
    }

    /// Whether one of `tracks` is in hand, and not a mix.
    fn held(&self, tracks: &[&Track]) -> bool {
        self.current(tracks).is_some()
            && matches!(chains::current(self.cx.session), Some(Chain::Voice(_)))
    }

    /// The name screen: a tap selects the strip's track, its first where
    /// it has more and none is current.
    fn select(
        &mut self,
        ui: &Ui,
        at: (&Strip<'_>, Rect),
        (name, tracks): (&str, &[&Track]),
        asks: &mut Asks,
    ) {
        let current = self.current(tracks);
        let Some(track) = current.or(tracks.first().copied()) else {
            return;
        };
        let key = Key {
            id: Id::unique(("mixer name", tracks[0].seq)),
            name: Text::SelectTrack.with(name),
            tip: None,
            on: Some(self.held(tracks)),
        };
        let does = vec![Action::Select(Select::Track(track.seq))];
        let (_, focused) = self.key(ui, at, (0.0, NAME), key, does, asks);
        if focused {
            let screen = draw::Sheet::of(at.1).screen();
            draw::ring(ui.painter(), screen, draw::SCREEN, self.cx.tokens);
        }
    }

    /// The mute and solo keys: on every track of the strip, at the next
    /// bar while the music plays, or at once with Shift. A song saved with
    /// the channel's own mute or solo on shows it on, and the key takes it
    /// off.
    fn silence(
        &mut self,
        ui: &Ui,
        at: (&Strip<'_>, Rect),
        (lane, tracks): (&Lane<'_>, &[&Track]),
        asks: &mut Asks,
    ) {
        let project = self.cx.session.project();
        let mutes = self.cx.session.mutes();
        let all: Vec<BlockId> = tracks.iter().map(|t| t.seq).collect();
        let sheet = draw::Sheet::of(at.1);
        for solo in [false, true] {
            let saved = (lane.param(project, if solo { "solo" } else { "mute" }))
                .filter(|p| p.value(project) >= 0.5);
            let live = if solo {
                all.iter().any(|&t| mutes.soloed(t))
            } else {
                all.iter().all(|&t| mutes.muted(t))
            };
            let mut does: Vec<Action> = (saved.iter()).map(|p| Action::Edit(p.set(0.0))).collect();
            if live || does.is_empty() {
                let (tracks, now) = (all.clone(), self.now);
                does.push(if solo {
                    Action::Solo { tracks, now }
                } else {
                    Action::Mute { tracks, now }
                });
            }
            let on = live || saved.is_some();
            let (span, of, tip) = if solo {
                ((MUTE, SOLO), Text::SoloOf, Text::Solo)
            } else {
                ((PAN, MUTE), Text::MuteOf, Text::Mute)
            };
            let key = Key {
                id: Id::unique(("mixer key", solo, lane.key)),
                name: of.with(lane.name),
                tip: Some(tip),
                on: Some(on),
            };
            let (held, focused) = self.key(ui, at, span, key, does, asks);
            if ui.clip_rect().intersects(at.1) {
                draw::key(ui, &sheet, (solo, on, held), (self.cx.tokens, self.parts));
                if focused {
                    draw::ring(ui.painter(), sheet.key(solo), draw::KEY, self.cx.tokens);
                }
            }
        }
    }

    /// A key over the strip's `span`, which does `does` when a finger lets
    /// go of it, or when it is focused and pressed: whether a finger is on
    /// it, and whether it is focused. It is off with nothing to do.
    fn key(
        &mut self,
        ui: &Ui,
        (strip, rect): (&Strip<'_>, Rect),
        span: (f32, f32),
        key: Key,
        does: Vec<Action>,
        asks: &mut Asks,
    ) -> (bool, bool) {
        let (tile, seen) = tile(ui, rect, span);
        let r = ui.interact(tile, key.id, Sense::focusable_noninteractive());
        let r = match key.tip {
            Some(text) => asks::tip(r, text),
            None => r,
        };
        let (role, enabled) = (egui::Role::Button, !does.is_empty());
        r.widget_info(|| match key.on {
            Some(on) => WidgetInfo::selected(role, enabled, on, &key.name),
            None => WidgetInfo::labeled(role, enabled, &key.name),
        });
        if enabled {
            ui.ctx().accesskit_node_builder(r.id, |node| {
                node.add_action(accesskit::Action::Click);
            });
        }
        self.reveal(&r, strip, asks);
        let mut times =
            ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
        if r.has_focus() {
            times += ui.input_mut(keys::presses);
        }
        for _ in 0..times {
            asks.actions.extend(does.iter().cloned());
        }
        let owner = r.id.value();
        if seen {
            asks.zones.push((owner, tile));
        }
        self.zones.push((owner, does));
        let held = (self.presses.iter()).any(|p| p.owner == owner && !p.slid);
        (held, r.has_focus())
    }

    /// A knob where `dial` says, its caption and its value. A finger takes
    /// it over the strip's `span`.
    fn knob(
        &self,
        ui: &Ui,
        at: (&Strip<'_>, Rect),
        (dial, span): (Dial, (f32, f32)),
        knob: Knob<'_>,
        asks: &mut Asks,
    ) {
        let project = self.cx.session.project();
        let param = knob.param.within(self.cx.scene);
        let per_point = -1.0 / f64::from(asks.turn.unwrap_or(knob::TURN));
        let r = self.slider(ui, at, span, (param, knob.tip, knob.name), per_point, asks);
        if !ui.clip_rect().intersects(at.1) {
            return;
        }
        let held = r.is_pointer_button_down_on();
        let target = Target::Param(param);
        let (value, stands) = asks.curves.shown(&target, project);
        let turned = (stands as f32, param.bipolar(), held);
        draw::knob(ui, dial, turned, (self.cx.tokens, self.parts));
        let locked = param.in_scene(project);
        let value = draw::minus(param.reads(value));
        let (painter, tokens) = (ui.painter(), self.cx.tokens);
        let look = (tokens, at.0.dark());
        let ink = draw::ink(look);
        (asks.curves).mark(painter, dial.ringed(), dial.scale, ink, &target);
        if !knob.close {
            draw::under(painter, dial, (knob.caption, &value, locked), look);
        } else if asks.reads(&r) {
            draw::close(painter, dial, (&value, true, locked), look);
        } else {
            draw::close(painter, dial, (knob.caption, false, locked), look);
        }
        if r.has_focus() {
            let knob = dial.rect();
            draw::ring(ui.painter(), knob, draw::round(knob), self.cx.tokens);
        }
    }

    /// The fader, its level, and its lights: what they listen to and their
    /// colour.
    fn fader(
        &self,
        ui: &Ui,
        at: (&Strip<'_>, Rect),
        (param, name): (Param, &str),
        (from, light): (Source, Rgba),
        asks: &mut Asks,
    ) {
        let project = self.cx.session.project();
        let param = param.within(self.cx.scene);
        let sheet = draw::Sheet::of(at.1);
        let per_point = -1.0 / f64::from(sheet.throw());
        let name = Text::Level.with(name);
        let level = (param, Some(Text::Level), &*name);
        let r = self.slider(ui, at, (SOLO, at.1.height()), level, per_point, asks);
        if !ui.clip_rect().intersects(at.1) {
            return;
        }
        let dark = at.0.dark();
        let (tokens, painter) = (self.cx.tokens, ui.painter());
        let unity = draw::unity(param.descriptor);
        draw::slot(painter, &sheet, (unity, dark), tokens);
        let lights = self.meters.of(from, self.cx.engine.is_some());
        draw::lights(painter, &sheet, (lights, light, dark), tokens);
        let target = Target::Param(param);
        let (value, stands) = asks.curves.shown(&target, project);
        let held = r.is_pointer_button_down_on();
        let cap = draw::cap(ui, &sheet, (stands as f32, dark, held), self.parts);
        let ink = draw::ink((tokens, dark));
        (asks.curves).mark(
            painter,
            sheet.reading().expand2(vec2(4.0, 0.0)),
            1.0,
            ink,
            &target,
        );
        draw::level(
            painter,
            &sheet,
            (
                &draw::minus(param.reads(value)),
                dark,
                param.in_scene(project),
            ),
            tokens,
        );
        if r.has_focus() {
            draw::ring(painter, cap, draw::cap_corners(dark), tokens);
        }
    }

    /// An upright slider over the strip's `span`, going `per_point` of its
    /// travel for each point down.
    fn slider(
        &self,
        ui: &Ui,
        (strip, rect): (&Strip<'_>, Rect),
        span: (f32, f32),
        (param, tip, name): (Param, Option<Text>, &str),
        per_point: f64,
        asks: &mut Asks,
    ) -> egui::Response {
        let project = self.cx.session.project();
        let target = Target::Param(param);
        let (tile, seen) = tile(ui, rect, span);
        let id = slider_id(param.block, param.descriptor.id);
        let r = ui.interact(tile, id, Sense::drag() | Sense::focusable_noninteractive());
        let r = match tip {
            Some(text) => asks::tip(r, text),
            None => r,
        };
        let value = target.value(project);
        r.widget_info(|| WidgetInfo::slider(true, value, name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_value(target.reads(project, value));
            if let Some(said) = param.lock_said(project) {
                node.set_description(said);
            }
        });
        self.reveal(&r, strip, asks);
        let travel = target.travel(project);
        asks::steer(ui, &r, target, travel, Sideways::Slides, asks);
        if seen {
            asks.controls.push(Control {
                owner: r.id.value(),
                rect: tile,
                policy: Policy::Newest,
                per_point: [0.0, per_point],
                target,
                also: None,
                sideways: Sideways::Slides,
                resets: true,
                layer: r.layer_id,
            });
        }
        r
    }

    /// Slides the rail to show `strip` whole once `r` on it takes the
    /// focus: a wide one's middle.
    fn reveal(&self, r: &egui::Response, strip: &Strip<'_>, asks: &mut Asks) {
        let Some(scroll) = self.scroll.filter(|_| r.gained_focus()) else {
            return;
        };
        let last = strip.places.end - 1;
        let to = [
            (strip.places.start + last) / 2,
            (strip.places.start + last).div_ceil(2),
        ]
        .into_iter()
        .fold(scroll, |scroll, place| self.rail.reveal(place, scroll));
        if to != scroll {
            asks.actions.push(Action::Slide(to - scroll));
        }
    }
}

/// A knob's or a fader's id: its param's.
fn slider_id(block: BlockId, param: &str) -> Id {
    Id::unique(("mixer slider", block, param))
}

/// The id of the level of the return on `send`, a param of the master's.
fn level_id(send: usize) -> String {
    format!("return_{}", chains::letter(send).to_ascii_lowercase())
}

/// The fader of the return on `send`.
pub fn return_fader(project: &Project, send: usize) -> Id {
    slider_id(project.topology().bus, &level_id(send))
}

/// The param `id` of `block`, if the song has it.
fn param(project: &Project, block: BlockId, id: &str) -> Option<Param> {
    Param::of(project, block, id)
}

/// The EQ and the filter of the mixer's `channel`, as the song or the
/// `scene` held has them, where `curves` have them now.
pub fn eq(project: &Project, channel: usize, scene: Option<usize>, curves: &Curves) -> EqSettings {
    let read = |what, flat: f32| {
        let param = param(project, Slot::MIXER, &format!("ch{}_{what}", channel + 1));
        param.map_or(flat, |p| curves.value(&p.within(scene), project) as f32)
    };
    let flat = EqSettings::FLAT;
    EqSettings {
        low: read("eq_low", flat.low),
        mid: read("eq_mid", flat.mid),
        mid_freq: read("eq_mid_freq", flat.mid_freq),
        high: read("eq_high", flat.high),
        low_freq: read("eq_low_freq", flat.low_freq),
        mid_q: read("eq_mid_q", flat.mid_q),
        high_freq: read("eq_high_freq", flat.high_freq),
        filter: read("filter", flat.filter),
    }
}

/// Where a finger takes what lies between `from` and `to` down the strip
/// `rect`, half the gap each side with it; and whether any of it shows. A
/// control scrolled out of view keeps its place for the keyboard.
fn tile(ui: &Ui, rect: Rect, (from, to): (f32, f32)) -> (Rect, bool) {
    let at = |y| pos2(rect.left() - SPACE / 2.0, rect.top() + y);
    let tile = Rect::from_min_size(at(from), vec2(rect.width() + SPACE, to - from));
    let shown = tile.intersect(ui.clip_rect());
    if shown.is_positive() {
        (shown, true)
    } else {
        (tile, false)
    }
}
