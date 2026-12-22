//! The mixer in the middle (D1, D2): nine strips on the track keys' rail,
//! each above its track's key, with the returns and the master fixed over
//! the last places.
//!
//! A strip is a mixer channel. Tracks that play one instrument share its
//! channel, so they share one strip as wide as their keys: the kit. One
//! that stands apart from the others shows where its strip is.
//!
//! A finger that goes sideways anywhere on the strips slides the rail,
//! and moves nothing else; a fader or a knob goes up and down. The mute
//! and solo keys are live, never an edit. Every finger is its own (TOUCH).

mod draw;
mod meters;

use core::ops::Range;

use confu_modules::mixer::EqSettings;
use confu_session::Select;
use confu_song::{BlockId, Project, Slot, Track};
use confu_surface::Policy;
use confu_widgets::strings::Text;
use confu_widgets::tokens::Rgba;
use egui::{Id, Rect, Sense, Ui, UiBuilder, WidgetInfo, accesskit, pos2, vec2};

use crate::app::Action;
use crate::control::{Control, Param, Sideways, Target};
use crate::mode::{Cx, Finger, Mode};
use crate::strip::{Rail, SPACE, VISIBLE};
use crate::view::{self, Asks};
use crate::{keys, pedal};
use draw::{Parts, Under};
use meters::{Meters, Source};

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
    /// What the strips' lights show.
    pub meters: Meters,
    /// The keys and name screens last drawn, by their zones' owners, and
    /// what a tap on each asks for.
    zones: Vec<(u64, Vec<Action>)>,
    presses: Vec<Press>,
    parts: Option<Parts>,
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

/// How many places at the end of the rail the returns and the master
/// keep: at least one stays for the tracks.
pub fn pinned(project: &Project) -> usize {
    (project.topology().returns.len() + 1).min(VISIBLE - 1)
}

/// A strip and the places it takes on the rail.
struct Strip<'a> {
    kind: Kind<'a>,
    places: Range<usize>,
}

enum Kind<'a> {
    /// A mixer channel, its number and the tracks that play through it.
    Channel(usize, usize, Vec<&'a Track>),
    /// A track apart from the others on its channel, its number, and the
    /// number of the strip they share.
    Apart(&'a Track, usize, usize),
    /// A return, by its send.
    Return(usize),
    Master,
}

/// The strips above the tracks' keys, in the tracks' order.
fn channels(project: &Project) -> Vec<Strip<'_>> {
    let tracks = project.tracks();
    let mut strips = Vec::new();
    let mut at = 0;
    while let Some(track) = tracks.get(at) {
        let shares = |t: &&Track| t.target == track.target;
        let first = tracks.iter().take_while(|t| !shares(t)).count();
        let Some(voice) = project.topology().voice(track.target) else {
            at += 1;
            continue;
        };
        let (kind, end) = if first == at {
            let run = tracks[at..].iter().take_while(shares).count();
            let all = tracks.iter().filter(shares).collect();
            (Kind::Channel(voice.channel, at + 1, all), at + run)
        } else {
            (Kind::Apart(track, at + 1, first + 1), at + 1)
        };
        strips.push(Strip {
            kind,
            places: at..end,
        });
        at = end;
    }
    strips
}

/// The strips fixed over the rail's last places: the returns in their
/// sends' order, then the master.
fn fixed(project: &Project) -> Vec<Strip<'_>> {
    let count = pinned(project);
    let mut sends: Vec<usize> = (project.topology().returns.iter())
        .map(|r| r.send)
        .collect();
    sends.sort_unstable();
    (sends.into_iter().take(count - 1).map(Kind::Return))
        .chain([Kind::Master])
        .zip(VISIBLE - count..)
        .map(|(kind, at)| Strip {
            kind,
            places: at..at + 1,
        })
        .collect()
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let rail = Rail {
            pinned: pinned(project),
            ..Rail::of(rect)
        };
        let parts = Parts::kept(self.parts.take(), ui.ctx(), cx.tokens);
        draw::well(ui.painter(), rect, cx.tokens);
        let mut desk = Desk {
            cx,
            rail,
            scroll: Some(self.scroll),
            parts: &parts,
            presses: &self.presses,
            meters: &self.meters,
            now: ui.input(|i| i.modifiers.shift),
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
        for strip in channels(project) {
            desk.strip(&under, &strip, asks);
        }
        desk.scroll = None;
        for strip in fixed(project) {
            desk.strip(ui, &strip, asks);
        }
        self.zones = desk.zones;
        self.parts = Some(parts);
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
    zones: Vec<(u64, Vec<Action>)>,
}

/// A key or a name screen, for keys and assistive tools.
struct Key {
    id: Id,
    name: String,
    tip: Option<Text>,
    /// Whether it is on, or its strip the current track's.
    on: bool,
}

impl Desk<'_> {
    fn strip(&mut self, ui: &Ui, strip: &Strip<'_>, asks: &mut Asks) {
        let (rail, scroll) = (self.rail, self.scroll.unwrap_or(0.0));
        let rect = rail
            .key(strip.places.start, scroll)
            .union(rail.key(strip.places.end - 1, scroll));
        let seen = rect.expand(SPACE / 2.0).intersects(ui.clip_rect());
        let project = self.cx.session.project();
        let look = (self.cx.tokens, self.parts);
        let sheet = draw::Sheet::of(rect);
        match &strip.kind {
            Kind::Channel(channel, number, tracks) => {
                let name = match tracks[..] {
                    [track] => track.name.as_str(),
                    _ => Text::Kit.name(),
                };
                let current = self.current(tracks);
                let light = (current.or(tracks.first().copied()))
                    .map(|t| crate::seq::light(t, &self.cx.tokens.colours)[1]);
                let ring = light.filter(|_| current.is_some());
                if seen {
                    draw::body(ui.painter(), rect, ring, self.cx.tokens);
                    let under = Under::Eq(eq(project, *channel));
                    let number = format!("{number:02}");
                    draw::screen(ui.painter(), &sheet, (&number, under), self.cx.tokens);
                }
                self.select(ui, (strip, rect), (name, tracks), asks);
                let param =
                    |what| param(project, Slot::MIXER, &format!("ch{}_{what}", channel + 1));
                if let Some(pan) = param("pan") {
                    self.pan(ui, (strip, rect), (pan, name), asks);
                }
                self.silence(ui, (strip, rect), (*channel, name, tracks), asks);
                if let Some(gain) = param("gain") {
                    let from = Source::Channel(Slot::MIXER, *channel as u8);
                    let lights = (from, light.unwrap_or(self.cx.tokens.colours.led));
                    self.fader(ui, (strip, rect), (gain, name), lights, asks);
                }
            }
            Kind::Apart(track, number, with) => {
                if seen {
                    let tracks = core::slice::from_ref(track);
                    let light = crate::seq::light(track, &self.cx.tokens.colours)[1];
                    let ring = self.current(tracks).map(|_| light);
                    draw::body(ui.painter(), rect, ring, self.cx.tokens);
                    let with = format!("{} {with:02}", Text::Kit.name());
                    let words = (&*format!("{number:02}"), Under::Words(&with));
                    draw::screen(ui.painter(), &sheet, words, self.cx.tokens);
                }
                self.select(ui, (strip, rect), (&track.name, &[track]), asks);
            }
            Kind::Return(send) => {
                let letter = char::from(b'A' + *send as u8).to_string();
                draw::body(ui.painter(), rect, None, look.0);
                let short = Text::ReturnShort.with(&letter);
                draw::screen(ui.painter(), &sheet, (&short, Under::Nothing), look.0);
                let id = format!("return_{}", letter.to_lowercase());
                let bus = project.topology().bus;
                if let Some(level) = param(project, bus, &id) {
                    let name = Text::SlReturn.with(&letter);
                    let lights = (Source::Channel(bus, *send as u8), look.0.colours.led);
                    self.fader(ui, (strip, rect), (level, &name), lights, asks);
                }
            }
            Kind::Master => {
                draw::dark(ui.painter(), rect, look.0);
                let words = (Text::MasterShort.name(), Under::Nothing);
                draw::screen(ui.painter(), &sheet, words, look.0);
                self.clips(ui, (strip, rect), asks);
                if let Some(gain) = param(project, project.topology().bus, "gain") {
                    let lights = (Source::Output, look.0.colours.led);
                    let level = (gain, Text::Master.name());
                    self.fader(ui, (strip, rect), level, lights, asks);
                }
            }
        }
    }

    /// The current track, if it is one of `tracks`.
    fn current<'t>(&self, tracks: &[&'t Track]) -> Option<&'t Track> {
        let current = self.cx.session.selection().track()?;
        tracks.iter().find(|t| t.seq == current).copied()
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
            on: current.is_some(),
        };
        let does = vec![Action::Select(Select::Track(track.seq))];
        let (_, focused) = self.key(ui, at, (0.0, NAME), key, does, asks);
        if focused {
            let screen = draw::Sheet::of(at.1).screen();
            draw::ring(ui.painter(), screen, draw::SCREEN, self.cx.tokens);
        }
    }

    /// The master's screen: a tap puts the clip lights out.
    fn clips(&mut self, ui: &Ui, at: (&Strip<'_>, Rect), asks: &mut Asks) {
        let key = Key {
            id: Id::unique("mixer clips"),
            name: Text::ClearClips.name().to_owned(),
            tip: Some(Text::ClearClips),
            on: self.meters.clipped(),
        };
        let does = vec![Action::ClearClips];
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
        (channel, name, tracks): (usize, &str, &[&Track]),
        asks: &mut Asks,
    ) {
        let project = self.cx.session.project();
        let mutes = self.cx.session.mutes();
        let all: Vec<BlockId> = tracks.iter().map(|t| t.seq).collect();
        let sheet = draw::Sheet::of(at.1);
        for solo in [false, true] {
            let id = format!("ch{}_{}", channel + 1, if solo { "solo" } else { "mute" });
            let saved = param(project, Slot::MIXER, &id).filter(|p| p.value(project) >= 0.5);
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
                id: Id::unique(("mixer key", solo, all[0])),
                name: of.with(name),
                tip: Some(tip),
                on,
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
    /// it, and whether it is focused.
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
            Some(text) => view::tip(r, text),
            None => r,
        };
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, key.on, &key.name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.add_action(accesskit::Action::Click);
        });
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

    /// The pan knob, its name and its value.
    fn pan(&self, ui: &Ui, at: (&Strip<'_>, Rect), (param, name): (Param, &str), asks: &mut Asks) {
        let project = self.cx.session.project();
        let travel = param.travel(project);
        let per_point = -1.0 / f64::from(pedal::TURN);
        let name = Text::PanOf.with(name);
        let level = (param, Text::Pan, &*name);
        let r = self.slider(ui, at, (NAME, PAN), level, per_point, asks);
        if !ui.clip_rect().intersects(at.1) {
            return;
        }
        let sheet = draw::Sheet::of(at.1);
        let held = r.is_pointer_button_down_on();
        draw::knob(
            ui,
            &sheet,
            (travel as f32, held),
            (self.cx.tokens, self.parts),
        );
        let value = draw::minus(param.reads(param.value(project)));
        draw::under(
            ui.painter(),
            &sheet,
            (Text::Pan.name(), &value),
            self.cx.tokens,
        );
        if r.has_focus() {
            let knob = sheet.knob();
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
        let sheet = draw::Sheet::of(at.1);
        let per_point = -1.0 / f64::from(sheet.throw());
        let name = Text::Level.with(name);
        let level = (param, Text::Level, &*name);
        let r = self.slider(ui, at, (SOLO, at.1.height()), level, per_point, asks);
        if !ui.clip_rect().intersects(at.1) {
            return;
        }
        let master = matches!(at.0.kind, Kind::Master);
        let (tokens, painter) = (self.cx.tokens, ui.painter());
        let unity = draw::unity(param.descriptor);
        draw::slot(painter, &sheet, (unity, master), tokens);
        let lights = self.meters.of(from, self.cx.engine.is_some());
        draw::lights(painter, &sheet, (lights, light, master), tokens);
        let travel = param.travel(project) as f32;
        let held = r.is_pointer_button_down_on();
        let cap = draw::cap(ui, &sheet, (travel, master, held), self.parts);
        draw::level(
            painter,
            &sheet,
            (&draw::minus(param.reads(param.value(project))), master),
            tokens,
        );
        if r.has_focus() {
            draw::ring(painter, cap, draw::cap_corners(master), tokens);
        }
    }

    /// An upright slider over the strip's `span`, going `per_point` of its
    /// travel for each point down.
    fn slider(
        &self,
        ui: &Ui,
        (strip, rect): (&Strip<'_>, Rect),
        span: (f32, f32),
        (param, tip, name): (Param, Text, &str),
        per_point: f64,
        asks: &mut Asks,
    ) -> egui::Response {
        let project = self.cx.session.project();
        let target = Target::Param(param);
        let (tile, seen) = tile(ui, rect, span);
        let id = Id::unique(("mixer slider", param.block, param.descriptor.id));
        let r = ui.interact(tile, id, Sense::drag() | Sense::focusable_noninteractive());
        let r = view::tip(r, tip);
        let value = target.value(project);
        r.widget_info(|| WidgetInfo::slider(true, value, name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_value(target.reads(project, value));
        });
        self.reveal(&r, strip, asks);
        let travel = target.travel(project);
        view::steer(ui, &r, target, travel, Sideways::Rests, asks);
        if seen {
            asks.controls.push(Control {
                owner: r.id.value(),
                rect: tile,
                policy: Policy::Newest,
                per_point: [0.0, per_point],
                target,
                sideways: Sideways::Rests,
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

/// The param `id` of `block`, if the song has it.
fn param(project: &Project, block: BlockId, id: &str) -> Option<Param> {
    Param::of(project, block, id)
}

/// The EQ and the filter of the mixer's `channel`, as the song has them.
fn eq(project: &Project, channel: usize) -> EqSettings {
    let read = |what, flat: f32| {
        let param = param(project, Slot::MIXER, &format!("ch{}_{what}", channel + 1));
        param.map_or(flat, |p| p.value(project) as f32)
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
